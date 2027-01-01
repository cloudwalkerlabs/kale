#!/usr/bin/env python3
"""Build and exercise an existing Android ComponentActivity forwarding Back to mount_view."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time
from xml.etree import ElementTree
from zipfile import ZipFile


FIXTURE = Path(__file__).resolve().parent
REPO = FIXTURE.parents[1]
WRAPPER = REPO / "cargo-kale/templates/android/gradlew"
APP_ID = "io.cloudwalkerlabs.kale.mountback"
HOST_ACTIVITY = f"{APP_ID}/.HostActivity"
HOST_CLASS = b"Lio/cloudwalkerlabs/kale/mountback/HostActivity;"
EXPECTED_JNI_SYMBOLS = (
    b"Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeMountPrimary",
    b"Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeMountSecondary",
    b"Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeDispatchBack",
    b"Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeUnmount",
)


def run(*command, env=None, capture=False):
    return subprocess.run(
        command,
        cwd=REPO,
        env=env,
        check=True,
        stdout=subprocess.PIPE if capture else None,
        text=True,
    ).stdout


def aapt2():
    sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if not sdk:
        raise SystemExit("Set ANDROID_HOME or ANDROID_SDK_ROOT to the Android SDK.")
    tools = Path(sdk) / "build-tools"
    versions = [
        version
        for version in tools.iterdir()
        if re.fullmatch(r"[0-9.]+", version.name) and (version / "aapt2").is_file()
    ]
    if not versions:
        raise SystemExit(f"No stable Android build-tools with aapt2 found in {tools}.")
    return max(versions, key=lambda path: tuple(map(int, path.name.split(".")))) / "aapt2"


def verify_apk(apk, aapt):
    with ZipFile(apk) as archive:
        dex = [
            archive.read(name)
            for name in archive.namelist()
            if re.fullmatch(r"classes\d*\.dex", name)
        ]
        has_host = any(HOST_CLASS in data for data in dex)
        library = archive.read("lib/arm64-v8a/libkale_android_mount_back_fixture.so")
        missing_symbols = [sym.decode() for sym in EXPECTED_JNI_SYMBOLS if sym not in library]

    manifest = run(aapt, "dump", "xmltree", apk, "--file", "AndroidManifest.xml", capture=True)
    checks = {
        "HostActivity in DEX": has_host,
        "HostActivity in manifest": f"{APP_ID}.HostActivity" in manifest,
        "KaleActivity not in manifest": "io.cloudwalkerlabs.kale.KaleActivity" not in manifest,
        "Custom JNI symbols present": not missing_symbols,
    }
    if not all(checks.values()):
        raise RuntimeError(
            f"{apk.name} verification failed: {checks}, missing_symbols={missing_symbols}"
        )
    print(f"Verified {apk.name}: {checks}", flush=True)


def device_test(serial, apk, screenshot_dir=None):
    if screenshot_dir is not None:
        screenshot_dir.mkdir(parents=True, exist_ok=True)

    def adb(*arguments, capture=False):
        return run("adb", "-s", serial, *arguments, capture=capture)

    def dump_texts():
        adb("shell", "uiautomator", "dump", "/data/local/tmp/kale-mount-back.xml", capture=True)
        xml = adb("shell", "cat", "/data/local/tmp/kale-mount-back.xml", capture=True)
        nodes = list(ElementTree.fromstring(xml).iter("node"))
        return nodes

    def wait_text(expected, *, present=True, timeout=20.0):
        deadline = time.monotonic() + timeout
        needle = expected.casefold()
        last_texts = []
        while time.monotonic() < deadline:
            nodes = dump_texts()
            last_texts = [n.get("text", "") for n in nodes if n.get("text")]
            match = next((n for n in nodes if needle in n.get("text", "").casefold()), None)
            if (match is not None) == present:
                return match
            time.sleep(0.25)
        raise RuntimeError(
            f"Timed out waiting for present={present} text={expected!r}; visible={last_texts}"
        )

    def tap(label):
        node = wait_text(label)
        left, top, right, bottom = map(int, re.findall(r"\d+", node.attrib["bounds"]))
        adb("shell", "input", "tap", str((left + right) // 2), str((top + bottom) // 2))
        time.sleep(0.35)

    def press_back():
        adb("shell", "input", "keyevent", "KEYCODE_BACK")
        time.sleep(0.5)

    def screenshot(name):
        if screenshot_dir is None:
            return
        target = screenshot_dir / f"{name}.png"
        with target.open("wb") as file:
            subprocess.run(
                ["adb", "-s", serial, "exec-out", "screencap", "-p"],
                check=True,
                stdout=file,
            )
        print(f"Saved screenshot: {target}", flush=True)

    adb("install", "-r", apk)
    try:
        adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
        adb("shell", "am", "start", "-S", "-W", "-n", HOST_ACTIVITY)

        # Initial state: both mounts live, zero fallbacks, zero recursion, zero drops.
        wait_text("Host: target=Primary | fallback=0 | recurse=0 | drops=0/0 | probes=0")
        wait_text("Primary Root | drawer=closed | nestedBack=0 | probes=0")
        wait_text("Secondary | step=2 | handled=0 | declined=0")
        screenshot("01-initial-two-mounts")

        # Build nested stack + nested scoped handler + modal drawer in Primary.
        tap("Push Detail")
        wait_text("Primary Detail | drawer=closed | nested=off | nestedBack=0")
        tap("Toggle Nested")
        wait_text("Nested Screen Active")
        tap("Open Drawer")
        wait_text("Primary Drawer Open")
        screenshot("02-primary-modal-drawer-over-nested")

        # 1. Modal priority: Back closes NavigationDrawer first, leaving Nested and Detail intact.
        press_back()
        wait_text("Primary Drawer Open", present=False)
        wait_text("Primary Detail | drawer=closed | nested=on | nestedBack=0")
        wait_text("Host: target=Primary | fallback=0 | recurse=0 | drops=0/0 | probes=0")

        # 2. Nested screen scoped handler runs ahead of NavigationStack and unmounts itself on cleanup.
        press_back()
        wait_text("Nested Screen Closed")
        wait_text("Primary Detail | drawer=closed | nested=off | nestedBack=1")
        wait_text("Host: target=Primary | fallback=0 | recurse=0 | drops=1/0 | probes=0")

        # 3. NavigationStack pops Detail back to Root (nested handler already removed).
        press_back()
        wait_text("Primary Root | drawer=closed | nestedBack=1 | probes=0")
        wait_text("Host: target=Primary | fallback=0 | recurse=0 | drops=1/0 | probes=0")

        # 4. Every Primary handler declines -> host fallback runs ONCE with zero recursion.
        #    Secondary still has step=2 active and must NOT be touched.
        press_back()
        wait_text("Host: target=Primary | fallback=1 | recurse=0 | drops=1/0 | probes=1")
        wait_text("Secondary | step=2 | handled=0 | declined=0")
        screenshot("03-after-primary-unwind-and-host-fallback")

        # 5. Two mounts stay independent: target Secondary and dispatch Back there.
        tap("Target Secondary")
        wait_text("Host: target=Secondary | fallback=1 | recurse=0 | drops=1/0 | probes=1")
        press_back()
        wait_text("Secondary | step=1 | handled=1 | declined=0")
        wait_text("Host: target=Secondary | fallback=1 | recurse=0 | drops=1/0 | probes=1")
        press_back()
        wait_text("Secondary | step=0 | handled=2 | declined=0")
        wait_text("Host: target=Secondary | fallback=1 | recurse=0 | drops=1/0 | probes=1")
        # Secondary now declines -> host fallback runs (fallback=2, recurse=0).
        press_back()
        wait_text("Secondary | step=0 | handled=2 | declined=1")
        wait_text("Host: target=Secondary | fallback=2 | recurse=0 | drops=1/0 | probes=1")

        # 6. Disposal releases Secondary's handler (drops goes 1/0 -> 1/1), and Back falls through to host.
        tap("Reset Secondary")
        wait_text("Secondary | step=2 | handled=2 | declined=1")
        tap("Unmount Secondary")
        wait_text("Host: target=Secondary | fallback=2 | recurse=0 | drops=1/1 | probes=1")
        wait_text("Reset Secondary", present=False)
        press_back()
        wait_text("Host: target=Secondary | fallback=3 | recurse=0 | drops=1/1 | probes=1")

        # 7. Remounting Primary releases old handler (drops=2/1) and does NOT duplicate dispatch.
        tap("Target Primary")
        tap("Remount Primary")
        wait_text("Host: target=Primary | fallback=3 | recurse=0 | drops=2/1 | probes=1")
        wait_text("Primary Root | drawer=closed | nestedBack=1 | probes=0")
        # Pressing Back once on remounted Primary at root must increment probes by EXACTLY 1 (1 -> 2).
        press_back()
        wait_text("Host: target=Primary | fallback=4 | recurse=0 | drops=2/1 | probes=2")
        screenshot("04-after-secondary-disposal-and-primary-remount")

        print(
            f"Verified modal priority, nested LIFO, handler removal, non-recursive host fallback, "
            f"mount independence, disposal, and remounting on {serial}",
            flush=True,
        )
    finally:
        adb("uninstall", APP_ID)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--serial",
        help="also install and run UI Back-forwarding checks on this arm64 adb device",
    )
    parser.add_argument(
        "--screenshot-dir",
        type=Path,
        help="save device screenshots at key steps to this directory (requires --serial)",
    )
    args = parser.parse_args()
    aapt = aapt2()

    with tempfile.TemporaryDirectory(prefix="kale-android-mount-back-") as directory:
        stage = Path(directory)
        shutil.copytree(FIXTURE / "rust", stage / "rust")
        shutil.copytree(FIXTURE / "android", stage / "android")
        shutil.copyfile(REPO / "Cargo.lock", stage / "Cargo.lock")
        (stage / "Cargo.toml").write_text(
            '[workspace]\nresolver = "2"\nmembers = ["rust"]\n'
            f'[workspace.dependencies]\nkale = {{ path = {json.dumps(str(REPO / "kale"))} }}\n',
            encoding="utf-8",
        )
        (stage / "android/settings.gradle.kts").write_text(
            "pluginManagement {\n"
            f"    includeBuild({json.dumps(str(REPO / 'kale-gradle-plugin'))})\n"
            "    repositories {\n"
            "        google()\n"
            "        mavenCentral()\n"
            "        gradlePluginPortal()\n"
            "    }\n"
            "}\n"
            "dependencyResolutionManagement {\n"
            "    repositories {\n"
            "        google()\n"
            "        mavenCentral()\n"
            "    }\n"
            "}\n"
            'rootProject.name = "kale-android-mount-back"\n'
            f"includeBuild({json.dumps(str(REPO / 'android-lib'))})\n",
            encoding="utf-8",
        )

        env = os.environ.copy()
        env.setdefault("CARGO_TARGET_DIR", str(REPO / "target"))
        run(
            WRAPPER,
            "-p",
            stage / "android",
            "-Pkale.abis=arm64-v8a",
            "assembleDebug",
            env=env,
        )
        (apk,) = (stage / "android/build/outputs/apk/debug").glob("*.apk")
        verify_apk(apk, aapt)
        if args.serial:
            device_test(args.serial, apk, screenshot_dir=args.screenshot_dir)


if __name__ == "__main__":
    main()
