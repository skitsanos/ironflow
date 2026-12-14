use std::process::Command;

const SEED_FLOW: &str = r#"
local flow = Flow.new("seed-cache")
flow:step("seed", nodes.cache_set({ key = "stuck", value = "v", backend = "file", cache_dir = "cache" }))
return flow
"#;

/// IF-220 (c), (f) and (l): a malformed or out-of-range value stops every command
/// before it does any work, naming the variable and its range.
#[test]
fn bounded_limits_are_rejected_at_startup_when_out_of_range() {
    let directory = tempfile::tempdir().unwrap();
    let flow = directory.path().join("seed.lua");
    std::fs::write(&flow, SEED_FLOW).unwrap();
    for (name, maximum) in [
        ("IRONFLOW_RUNTIME_SHUTDOWN_SECONDS", 3_600_u64),
        ("IRONFLOW_MAX_REPEAT_ITERATIONS", 1_024),
        ("IRONFLOW_REDIS_RESPONSE_TIMEOUT_MS", 600_000),
    ] {
        for value in ["abc", "0", "-1", &(maximum + 1).to_string()] {
            let output = Command::new(env!("CARGO_BIN_EXE_ironflow"))
                .current_dir(directory.path())
                .arg("validate")
                .arg(&flow)
                .env(name, value)
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{name}={value}: {stderr}");
            assert!(
                stderr.contains(name) && stderr.contains(&maximum.to_string()),
                "{name}={value}: {stderr}"
            );
        }
        let accepted = Command::new(env!("CARGO_BIN_EXE_ironflow"))
            .current_dir(directory.path())
            .arg("validate")
            .arg(&flow)
            .env(name, maximum.to_string())
            .output()
            .unwrap();
        assert!(accepted.status.success(), "{name}={maximum}");
    }
}
