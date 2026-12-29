#[cfg(all(target_os = "macos", not(feature = "gtk")))]
mod appkit;

fn main() {
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    appkit::run();

    #[cfg(not(all(target_os = "macos", not(feature = "gtk"))))]
    eprintln!("This example requires AppKit on macOS.");
}
