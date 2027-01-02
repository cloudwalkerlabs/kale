fn main() {
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    if std::env::args().any(|arg| arg == "--check") {
        jmap_client::check_appkit_compose();
        return;
    }
    jmap_client::run();
}
