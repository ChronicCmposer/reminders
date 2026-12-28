pub trait LogSink: Send + Sync {
    fn error(&self, message: &str);
}

pub struct StderrLog;

impl LogSink for StderrLog {
    fn error(&self, message: &str) {
        eprintln!("error: {message}");
    }
}
