// Integration tests that spin real Docker containers.
// Gated by RUN_INTEGRATION_TESTS=1 environment variable.
//
// Prerequisites:
//   - Docker daemon running
//   - `aiwander/sandbox:latest` image built (bash scripts/build-image.sh)
//   - `aiwander-sandbox` network created (bash scripts/setup-network.sh)
//   - `aiwander_workspace` volume created (docker volume create aiwander_workspace)

use serde_json::json;
use std::io::Write;
use std::process::Command;

fn integration_enabled() -> bool {
    std::env::var("RUN_INTEGRATION_TESTS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn call_tool(tool_name: &str, args: &serde_json::Value) -> serde_json::Value {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": tool_name,
            "arguments": args
        }
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_mcp-container-exec"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Failed to start mcp-container-exec binary");

    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{}", serde_json::to_string(&request).unwrap());
        drop(stdin);
    }

    let output = child.wait_with_output().expect("Failed to wait for binary");
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Parse the first JSON line from stdout
    for line in stdout.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            return v;
        }
    }

    json!({"error": "No JSON response from binary"})
}

fn extract_tool_text(response: &serde_json::Value) -> String {
    response
        .pointer("/result/content/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

#[test]
fn test_shell_exec_echo() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    let resp = call_tool("shell_exec", &json!({"command": "echo hello world"}));
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();

    assert_eq!(result["exit_code"], 0);
    assert!(result["stdout"].as_str().unwrap().contains("hello world"));
}

#[test]
fn test_write_and_read_file() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    // Write
    let write_resp = call_tool(
        "write_file",
        &json!({
            "path": "/workspace/test_integration.txt",
            "content": "integration test content"
        }),
    );
    let write_text = extract_tool_text(&write_resp);
    let write_result: serde_json::Value = serde_json::from_str(&write_text).unwrap();
    assert!(write_result.get("bytes_written").is_some());

    // Read
    let read_resp = call_tool(
        "read_file",
        &json!({"path": "/workspace/test_integration.txt"}),
    );
    let read_text = extract_tool_text(&read_resp);
    let read_result: serde_json::Value = serde_json::from_str(&read_text).unwrap();
    assert!(read_result["content"]
        .as_str()
        .unwrap()
        .contains("integration test content"));
}

#[test]
fn test_list_workspace() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    let resp = call_tool("list_workspace", &json!({}));
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(result.get("tree").is_some());
}

#[test]
fn test_python_run_hello() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    let resp = call_tool(
        "python_run",
        &json!({"script": "print('hello from python')"}),
    );
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result["exit_code"], 0);
    assert!(result["stdout"]
        .as_str()
        .unwrap()
        .contains("hello from python"));
}

#[test]
fn test_cargo_build_hello_world() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    // Write a minimal Cargo project
    call_tool(
        "write_file",
        &json!({
            "path": "/workspace/hello/Cargo.toml",
            "content": "[package]\nname = \"hello\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"
        }),
    );
    call_tool(
        "write_file",
        &json!({
            "path": "/workspace/hello/src/main.rs",
            "content": "fn main() { println!(\"Hello from cargo!\"); }\n"
        }),
    );

    // Build
    let resp = call_tool(
        "cargo_build",
        &json!({"manifest_path": "/workspace/hello/Cargo.toml", "release": false}),
    );
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    // May take a while on first build (downloading crates index)
    assert!(
        result["exit_code"] == 0,
        "cargo build failed: {}",
        result["stderr"]
    );
}

#[test]
fn test_container_cannot_reach_localhost() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    // Try to curl localhost — should fail (iptables blocks private ranges)
    let resp = call_tool(
        "shell_exec",
        &json!({
            "command": "curl -s --connect-timeout 3 http://127.0.0.1/ 2>&1 || echo BLOCKED",
            "timeout_secs": 10
        }),
    );
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    let stdout = result["stdout"].as_str().unwrap_or("");
    let stderr = result["stderr"].as_str().unwrap_or("");
    // Either curl fails or iptables drops the packet
    assert!(
        stdout.contains("BLOCKED")
            || stdout.contains("refused")
            || stderr.contains("refused")
            || stderr.contains("timed out")
            || result["exit_code"] != 0,
        "Container should NOT be able to reach localhost"
    );
}

#[test]
fn test_workspace_clear() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    // Write a file, clear, verify it's gone
    call_tool(
        "write_file",
        &json!({
            "path": "/workspace/clear_test.txt",
            "content": "temp"
        }),
    );

    let resp = call_tool("workspace_clear", &json!({}));
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(result.get("status").is_some());

    // Verify file is gone
    let read_resp = call_tool("read_file", &json!({"path": "/workspace/clear_test.txt"}));
    let read_text = extract_tool_text(&read_resp);
    assert!(read_text.contains("error") || read_text.contains("No such file"));
}

#[test]
fn test_git_clone_valid() {
    if !integration_enabled() {
        eprintln!("Skipping integration test (set RUN_INTEGRATION_TESTS=1)");
        return;
    }

    // Clone a small public repo
    let resp = call_tool(
        "git_clone",
        &json!({
            "repo_url": "https://github.com/AIWander/cpc-paths.git",
            "dest": "cpc-paths-test"
        }),
    );
    let text = extract_tool_text(&resp);
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        result["exit_code"] == 0,
        "git clone failed: {}",
        result["stderr"]
    );
}
