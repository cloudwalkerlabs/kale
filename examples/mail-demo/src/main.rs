fn main() {
    tracing_subscriber::fmt::init();
    if std::env::args().any(|arg| arg == "--portable") {
        mail_demo::force_portable_mode();
    }
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if std::env::args().any(|arg| arg == "--check") {
        mail_demo::host::appkit::check();
        return;
    }
    mail_demo::run();
}
