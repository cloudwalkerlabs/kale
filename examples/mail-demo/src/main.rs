fn main() {
    tracing_subscriber::fmt::init();
    if std::env::args().any(|arg| arg == "--portable") {
        mail_demo::force_portable_mode();
    }
    mail_demo::run();
}
