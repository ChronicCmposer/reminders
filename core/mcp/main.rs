use std::process::ExitCode;

fn main() -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("reminders-mcp: runtime setup failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(reminders_mcp_lib::run_stdio()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("reminders-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
