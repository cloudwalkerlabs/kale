#[cfg(windows)]
mod host;

#[cfg(windows)]
fn main() {
    host::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("winui-host-demo requires Windows.");
}
