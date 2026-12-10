//! IF-183: what a fresh connection sees while `ironflow serve` drains.
#![cfg(unix)]

use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const HOLD_SECONDS: u64 = 6;

/// Every probe uses its own client, so it opens a new TCP connection instead
/// of reusing one that was accepted before the signal.
fn fresh_client(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .timeout(timeout)
        .build()
        .unwrap()
}

async fn wait_until_live(base: &str, server: &mut tokio::process::Child, log: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(
            server.try_wait().unwrap().is_none(),
            "server exited: {}",
            std::fs::read_to_string(log).unwrap()
        );
        let live = fresh_client(Duration::from_secs(2))
            .get(format!("{base}/health/live"))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success());
        if live {
            return;
        }
        assert!(Instant::now() < deadline, "server startup deadline");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_until_running(base: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let runs: Value = fresh_client(Duration::from_secs(2))
            .get(format!("{base}/runs?status=running"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if runs.to_string().contains("\"running\"") {
            return;
        }
        assert!(Instant::now() < deadline, "run never started: {runs}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Long enough for a slow host to answer, and still below the hold, so a
/// connection that waited for the drain to end fails instead of passing.
const PROBE_TIMEOUT: Duration = Duration::from_secs(HOLD_SECONDS / 2);

/// Poll readiness on fresh connections until the server reports draining.
async fn wait_until_draining(base: &str) -> Value {
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        let ready = fresh_client(PROBE_TIMEOUT)
            .get(format!("{base}/health/ready"))
            .send()
            .await
            .expect("a fresh connection must be answered during the drain");
        if ready.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            return ready.json().await.unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "the server never reported draining"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn fresh_connections_are_answered_while_an_accepted_run_drains() {
    let directory = tempfile::tempdir().unwrap();
    let flows = directory.path().join("flows");
    std::fs::create_dir(&flows).unwrap();
    std::fs::write(
        flows.join("hold.lua"),
        format!(
            "local flow = Flow.new('hold')\n\
             flow:step('hold', nodes.delay({{ seconds = {HOLD_SECONDS} }}))\n\
             return flow\n"
        ),
    )
    .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let log_path = directory.path().join("server.log");
    let mut server = tokio::process::Command::new(env!("CARGO_BIN_EXE_ironflow"))
        .current_dir(directory.path())
        .env("IRONFLOW_ALLOW_UNAUTHENTICATED_API", "true")
        .env("IRONFLOW_SHUTDOWN_GRACE_SECONDS", "30")
        .env_remove("IRONFLOW_API_KEY")
        .args(["serve", "--host", "127.0.0.1", "--port"])
        .arg(address.port().to_string())
        .arg("--store-dir")
        .arg(directory.path().join("runs"))
        .arg("--flows-dir")
        .arg(&flows)
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log_path).unwrap())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let base = format!("http://{address}");
    wait_until_live(&base, &mut server, &log_path).await;

    let accepted = tokio::spawn({
        let base = base.clone();
        async move {
            fresh_client(Duration::from_secs(60))
                .post(format!("{base}/flows/run"))
                .json(&json!({"file": "hold.lua"}))
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    });
    wait_until_running(&base).await;

    let pid = i32::try_from(server.id().unwrap()).unwrap();
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    let signalled = Instant::now();

    // Readiness on connections opened after the signal, until the drain is
    // visible. "Answered during the drain" is proved below by the accepted run
    // still holding, not by a latency bound, so a slow host cannot fail it
    // (IF-277).
    let body = wait_until_draining(&base).await;
    assert_eq!(body["status"], "draining");

    // New work on a fresh connection is refused with the retry signal.
    let refused = fresh_client(PROBE_TIMEOUT)
        .post(format!("{base}/flows/run"))
        .json(&json!({"file": "hold.lua"}))
        .send()
        .await
        .expect("a fresh run request must be answered during the drain");
    assert_eq!(refused.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);

    // Validation evaluates a Lua chunk, so it is new work as well (IF-220 b).
    let validation = fresh_client(PROBE_TIMEOUT)
        .post(format!("{base}/flows/validate"))
        .json(&json!({"file": "hold.lua"}))
        .send()
        .await
        .expect("a fresh validation request must be answered during the drain");
    assert_eq!(
        validation.status(),
        reqwest::StatusCode::SERVICE_UNAVAILABLE
    );
    let body: Value = validation.json().await.unwrap();
    assert!(body.to_string().contains("draining"), "{body}");

    // Every probe above was answered while the accepted run still held. A
    // server that served fresh connections only after draining would have
    // finished the run first.
    assert!(
        !accepted.is_finished(),
        "fresh connections were answered only after the accepted run ended"
    );

    // The accepted run still drains to completion inside the grace.
    let run = accepted.await.unwrap();
    assert_eq!(run["status"], "success", "{run}");
    let status = tokio::time::timeout(Duration::from_secs(10), server.wait())
        .await
        .expect("server must exit once the accepted run has drained")
        .unwrap();
    assert!(status.success(), "{status:?}");
    assert!(
        signalled.elapsed() < Duration::from_secs(HOLD_SECONDS + 8),
        "drain took {:?}",
        signalled.elapsed()
    );

    // After exit the port refuses connections.
    assert!(
        fresh_client(Duration::from_secs(2))
            .get(format!("{base}/health/ready"))
            .send()
            .await
            .is_err()
    );
}
