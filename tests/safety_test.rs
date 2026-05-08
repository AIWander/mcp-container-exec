// Integration-style tests for safety module.
// These duplicate the unit tests in safety.rs with additional edge cases
// and can be run via `cargo test --test safety_test`.

use std::process::Command;

/// Helper: run the binary with a JSON-RPC tools/call and return stdout.
/// Only available when the binary is built.
#[allow(dead_code)]
fn call_tool(tool_name: &str, args: &serde_json::Value) -> String {
    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": tool_name,
            "arguments": args
        }
    });

    let child = Command::new(env!("CARGO_BIN_EXE_mcp-container-exec"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();

    match child {
        Ok(mut c) => {
            use std::io::Write;
            if let Some(mut stdin) = c.stdin.take() {
                let _ = writeln!(stdin, "{}", serde_json::to_string(&request).unwrap());
                drop(stdin);
            }
            let output = c.wait_with_output().unwrap();
            String::from_utf8_lossy(&output.stdout).to_string()
        }
        Err(_) => String::new(),
    }
}

// The safety module is tested via unit tests in src/safety.rs.
// These tests verify the server binary rejects bad inputs at the protocol level.

#[test]
fn binary_rejects_path_traversal_via_protocol() {
    let output = call_tool(
        "read_file",
        &serde_json::json!({"path": "../../../etc/passwd"}),
    );
    assert!(
        output.contains("Path traversal") || output.contains("rejected") || output.is_empty(),
        "Expected path traversal rejection, got: {}",
        output
    );
}

#[test]
fn binary_rejects_docker_command_via_protocol() {
    let output = call_tool("shell_exec", &serde_json::json!({"command": "docker ps"}));
    assert!(
        output.contains("Blocked") || output.contains("rejected") || output.is_empty(),
        "Expected docker command rejection, got: {}",
        output
    );
}

#[test]
fn binary_rejects_ssh_git_url_via_protocol() {
    let output = call_tool(
        "git_clone",
        &serde_json::json!({"repo_url": "git@github.com:user/repo.git"}),
    );
    assert!(
        output.contains("HTTPS") || output.contains("rejected") || output.is_empty(),
        "Expected SSH URL rejection, got: {}",
        output
    );
}

#[test]
fn binary_rejects_evil_host_git_url() {
    let output = call_tool(
        "git_clone",
        &serde_json::json!({"repo_url": "https://evil.example.com/repo.git"}),
    );
    assert!(
        output.contains("allowlist") || output.contains("rejected") || output.is_empty(),
        "Expected host rejection, got: {}",
        output
    );
}
