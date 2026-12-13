// Production code handles failure explicitly. The remaining `expect`/`unwrap`
// sites carry a scoped allowance naming the invariant that makes them
// infallible (IF-171); test modules are exempt.
#![warn(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
// Functions stay within the thresholds in `clippy.toml` (IF-165). A scoped
// allowance names the single responsibility that justifies the length.
#![warn(clippy::too_many_lines, clippy::cognitive_complexity)]
#![cfg_attr(test, allow(clippy::too_many_lines, clippy::cognitive_complexity))]

use tracing_subscriber::EnvFilter;

fn exit_with_error(error: anyhow::Error) -> ! {
    let diagnostic = ironflow::util::sensitive_url::redact_sensitive_text(&format!("{error:#}"));
    eprintln!("Error: {diagnostic}");
    std::process::exit(1);
}

fn main() {
    // SAFETY: this is the first operation in synchronous `main`; no Tokio
    // runtime, tracing subscriber, or application worker thread exists yet.
    let loaded_dotenv = match unsafe { ironflow::cli::bootstrap_environment() } {
        Ok(path) => path,
        Err(error) => exit_with_error(error),
    };
    // Process-wide: every TLS client (stores, SQL nodes, Redis) relies on the
    // Rustls default provider being installed before the runtime starts.
    ironflow::initialize_tls_provider();

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    if let Some(path) = loaded_dotenv {
        tracing::info!(path = %path.display(), "Loaded dotenv file");
    }

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => exit_with_error(error.into()),
    };

    if let Err(error) = runtime.block_on(ironflow::cli::run_cli()) {
        exit_with_error(error);
    }
    shutdown(runtime);
}

fn shutdown(runtime: tokio::runtime::Runtime) {
    // Dropping the runtime would wait for every blocking closure to return.
    // A worker inside an uninterruptible call is abandoned to process exit
    // after `IRONFLOW_RUNTIME_SHUTDOWN_SECONDS` (IF-183, IF-220).
    runtime.shutdown_timeout(ironflow::util::limits::runtime_shutdown_timeout());
}

#[cfg(test)]
mod tests {
    use std::{
        process::Command,
        time::{Duration, Instant},
    };

    #[test]
    fn shutdown_worker() {
        if std::env::var_os("IRONFLOW_TEST_SHUTDOWN").is_none() {
            return;
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (started, ready) = std::sync::mpsc::channel();
        runtime.spawn_blocking(move || {
            started.send(()).unwrap();
            loop {
                std::thread::park();
            }
        });
        ready.recv().unwrap();
        super::shutdown(runtime);
    }

    /// Run the stuck flow and return how long the process lived after its start.
    fn stuck_run_lifetime(bound_seconds: Option<&str>, watchdog: Duration) -> Duration {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "tests::shutdown_worker"])
            .env("IRONFLOW_TEST_SHUTDOWN", "1");
        command.env_remove("IRONFLOW_RUNTIME_SHUTDOWN_SECONDS");
        if let Some(seconds) = bound_seconds {
            command.env("IRONFLOW_RUNTIME_SHUTDOWN_SECONDS", seconds);
        }
        let mut child = command.spawn().unwrap();

        let started = Instant::now();
        let deadline = started + watchdog;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("process still alive {:?}", started.elapsed());
            }
            std::thread::sleep(Duration::from_millis(100));
        };

        assert!(status.success(), "{status:?}");
        started.elapsed()
    }

    #[test]
    fn a_stuck_blocking_worker_does_not_hold_the_process_after_the_result() {
        // The five-second runtime shutdown bound, with margin for a loaded test
        // host.
        let lifetime = stuck_run_lifetime(None, Duration::from_secs(20));
        // The worker really was stuck: exit waited for the bound, not for it.
        assert!(
            lifetime >= Duration::from_secs(5),
            "exited after {lifetime:?}; the worker was not stuck"
        );
    }

    /// IF-220 (c): the bound is `IRONFLOW_RUNTIME_SHUTDOWN_SECONDS`. A longer
    /// value is asserted from below only, so a loaded host cannot fail it.
    #[test]
    fn the_runtime_shutdown_bound_is_configurable() {
        let lifetime = stuck_run_lifetime(Some("8"), Duration::from_secs(60));
        assert!(
            lifetime >= Duration::from_secs(8),
            "exited after {lifetime:?}; the configured bound was not applied"
        );
    }
}
