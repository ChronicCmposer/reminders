pub trait LogSink: Send + Sync {
    fn info(&self, _message: &str) {}

    fn error(&self, message: &str);
}

pub struct StderrLog;

impl LogSink for StderrLog {
    fn info(&self, message: &str) {
        eprintln!("info: {message}");
    }

    fn error(&self, message: &str) {
        eprintln!("error: {message}");
    }
}
