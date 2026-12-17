use tracing_subscriber::EnvFilter;

/// JSON logs on stderr. Third-party crates are capped at `warn` so their debug
/// output (which may carry payloads) never reaches the logs.
pub fn init(level: &str) {
    let filter = EnvFilter::new(format!("warn,booking={level},booking_api={level}"));
    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}
