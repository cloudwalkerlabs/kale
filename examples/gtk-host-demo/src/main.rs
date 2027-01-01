#[cfg(any(target_os = "linux", all(target_os = "macos", feature = "gtk")))]
mod host;

fn main() {
    #[cfg(any(target_os = "linux", all(target_os = "macos", feature = "gtk")))]
    {
        if std::env::args().any(|arg| arg == "--check") {
            host::check();
            return;
        }
        host::run();
    }

    #[cfg(not(any(target_os = "linux", all(target_os = "macos", feature = "gtk"))))]
    {
        let _ = kale::IS_DESKTOP;
        eprintln!("gtk-host-demo requires the GTK backend. On macOS, run with `--features gtk`.");
    }
}
