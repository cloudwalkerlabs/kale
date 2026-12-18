# Releasing Speck

Update the workspace version and Speck dependency versions in the root
`Cargo.toml`, then commit the updated lockfile. Tag the release commit
`vX.Y.Z`. **Publish Speck** runs on that tag, and can also be dispatched
manually with the same tag selected.

The workflow runs CI, publishes the Rust libraries to crates.io, publishes
`android-lib` and `standalone-host` to Maven Central, and publishes the
Android plugins to the Gradle Plugin Portal. It publishes `cargo-speck`
once the Android artifacts are publicly available. Wait for the fresh
Linux and Android app builds to pass before announcing the release.

Configure the repository secret `CARGO_REGISTRY_TOKEN` with permission to
publish all six crates, including creating them on the first release.
The Android publishing steps use `MAVEN_CENTRAL_USERNAME`,
`MAVEN_CENTRAL_PASSWORD`, `SIGNING_KEY`, `GRADLE_PUBLISH_KEY`, and
`GRADLE_PUBLISH_SECRET`. Set `SIGNING_KEY_ID` and `SIGNING_PASSWORD` if the
signing key requires them.

If a registry needs more time to make a release available, wait for it to
appear and rerun failed jobs on the original tag. Completed jobs stay
published, and crate publishing skips versions already uploaded from the
same commit. If a Maven or Plugin Portal upload succeeded but its job
failed, check that registry's deployment status before retrying the
upload.
