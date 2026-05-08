use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{docker, safety};

// ---------------------------------------------------------------------------
// Tool definitions (JSON Schema)
// ---------------------------------------------------------------------------

pub fn get_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "shell_exec",
            "description": "Execute a shell command inside a sandboxed Docker container. Runs `bash -c <command>` with strict resource limits (2 GB RAM, 2 CPUs, 256 PIDs). The workspace at /workspace persists across calls.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to execute" },
                    "timeout_secs": { "type": "integer", "description": "Timeout in seconds (default 60, max 300)", "default": 60 },
                    "env": { "type": "object", "description": "Extra environment variables", "additionalProperties": { "type": "string" } }
                },
                "required": ["command"]
            }
        }),
        json!({
            "name": "read_file",
            "description": "Read a file from the container workspace. Path must be under /workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path under /workspace" }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "write_file",
            "description": "Write content to a file in the container workspace. Creates parent directories automatically. Path must be under /workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Destination path under /workspace" },
                    "content": { "type": "string", "description": "File content to write" }
                },
                "required": ["path", "content"]
            }
        }),
        json!({
            "name": "list_workspace",
            "description": "List files and directories in the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory to list (default /workspace)", "default": "/workspace" },
                    "max_depth": { "type": "integer", "description": "Maximum directory depth (default 3)", "default": 3 }
                }
            }
        }),
        json!({
            "name": "cargo_build",
            "description": "Build a Rust project inside the sandbox. Convenience wrapper around shell_exec that invokes `cargo build`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "manifest_path": { "type": "string", "description": "Path to Cargo.toml (default /workspace/Cargo.toml)", "default": "/workspace/Cargo.toml" },
                    "release": { "type": "boolean", "description": "Build in release mode (default true)", "default": true },
                    "features": { "type": "array", "items": { "type": "string" }, "description": "Cargo features to enable" }
                }
            }
        }),
        json!({
            "name": "python_run",
            "description": "Run a Python script inside the sandbox. Optionally installs pip requirements first. Uses a persistent venv at /workspace/.venv.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Python script source code to execute" },
                    "requirements": { "type": "array", "items": { "type": "string" }, "description": "pip packages to install before running" },
                    "timeout_secs": { "type": "integer", "description": "Timeout in seconds (default 60, max 300)", "default": 60 }
                },
                "required": ["script"]
            }
        }),
        json!({
            "name": "workspace_clear",
            "description": "Delete all files in /workspace. This is destructive and requires explicit invocation.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "git_clone",
            "description": "Clone a git repository into the workspace. Only HTTPS URLs to approved hosts (GitHub, GitLab, Bitbucket, Codeberg, sr.ht) are allowed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo_url": { "type": "string", "description": "HTTPS git URL to clone" },
                    "dest": { "type": "string", "description": "Subdirectory name under /workspace (default: repo name)" }
                },
                "required": ["repo_url"]
            }
        }),
    ]
}

// ---------------------------------------------------------------------------
// Tool dispatcher
// ---------------------------------------------------------------------------

pub async fn execute_tool(name: &str, args: &Value) -> Value {
    match name {
        "shell_exec" => shell_exec(args).await,
        "read_file" => read_file(args).await,
        "write_file" => write_file(args).await,
        "list_workspace" => list_workspace(args).await,
        "cargo_build" => cargo_build(args).await,
        "python_run" => python_run(args).await,
        "workspace_clear" => workspace_clear(args).await,
        "git_clone" => git_clone(args).await,
        _ => json!({"error": format!("Unknown tool: {}", name)}),
    }
}

// ---------------------------------------------------------------------------
// Tool implementations
// ---------------------------------------------------------------------------

async fn shell_exec(args: &Value) -> Value {
    let command = match args.get("command").and_then(|v| v.as_str()) {
        Some(c) => c,
        None => return json!({"error": "Missing required parameter: command"}),
    };

    if let Err(e) = safety::sanitize_command(command) {
        return json!({"error": format!("Command rejected: {}", e)});
    }

    let timeout = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(60);

    let env_vars = parse_env_vars(args);

    match docker::run_in_container(&["bash", "-c", command], timeout, &env_vars, None).await {
        Ok(r) => json!({
            "stdout": r.stdout,
            "stderr": r.stderr,
            "exit_code": r.exit_code,
            "duration_ms": r.duration_ms,
            "container_id": r.container_id,
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn read_file(args: &Value) -> Value {
    let path = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) => p,
        None => return json!({"error": "Missing required parameter: path"}),
    };

    let validated = match safety::validate_workspace_path(path) {
        Ok(p) => p,
        Err(e) => return json!({"error": format!("Path rejected: {}", e)}),
    };

    match docker::run_in_container(&["cat", &validated], 30, &[], None).await {
        Ok(r) if r.exit_code == 0 => json!({ "content": r.stdout }),
        Ok(r) => json!({
            "error": format!("cat failed (exit {}): {}", r.exit_code, r.stderr.trim()),
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn write_file(args: &Value) -> Value {
    let path = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) => p,
        None => return json!({"error": "Missing required parameter: path"}),
    };
    let content = match args.get("content").and_then(|v| v.as_str()) {
        Some(c) => c,
        None => return json!({"error": "Missing required parameter: content"}),
    };

    let validated = match safety::validate_workspace_path(path) {
        Ok(p) => p,
        Err(e) => return json!({"error": format!("Path rejected: {}", e)}),
    };

    let hash = hex::encode(Sha256::digest(content.as_bytes()));
    let bytes = content.len();

    // mkdir -p for parent, then cat from stdin
    let write_cmd = format!(
        "mkdir -p \"$(dirname '{}')\" && cat > '{}'",
        validated, validated
    );

    match docker::run_in_container(&["bash", "-c", &write_cmd], 30, &[], Some(content)).await {
        Ok(r) if r.exit_code == 0 => json!({
            "bytes_written": bytes,
            "sha256": hash,
        }),
        Ok(r) => json!({
            "error": format!("Write failed (exit {}): {}", r.exit_code, r.stderr.trim()),
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn list_workspace(args: &Value) -> Value {
    let path = args
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("/workspace");

    let validated = match safety::validate_workspace_path(path) {
        Ok(p) => p,
        Err(e) => return json!({"error": format!("Path rejected: {}", e)}),
    };

    let max_depth = args
        .get("max_depth")
        .and_then(|v| v.as_u64())
        .unwrap_or(3)
        .min(10);

    let cmd = format!("find '{}' -maxdepth {} | head -500", validated, max_depth);

    match docker::run_in_container(&["bash", "-c", &cmd], 30, &[], None).await {
        Ok(r) if r.exit_code == 0 => json!({ "tree": r.stdout }),
        Ok(r) => json!({
            "error": format!("list failed (exit {}): {}", r.exit_code, r.stderr.trim()),
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn cargo_build(args: &Value) -> Value {
    let manifest = args
        .get("manifest_path")
        .and_then(|v| v.as_str())
        .unwrap_or("/workspace/Cargo.toml");

    let validated = match safety::validate_workspace_path(manifest) {
        Ok(p) => p,
        Err(e) => return json!({"error": format!("Path rejected: {}", e)}),
    };

    let release = args
        .get("release")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let features: Vec<&str> = args
        .get("features")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();

    let mut cmd = format!("cargo build --manifest-path '{}'", validated);
    if release {
        cmd.push_str(" --release");
    }
    if !features.is_empty() {
        cmd.push_str(&format!(" --features '{}'", features.join(",")));
    }

    match docker::run_in_container(&["bash", "-c", &cmd], 300, &[], None).await {
        Ok(r) => {
            let artifact_path = if release {
                Some("/workspace/target/release/")
            } else {
                Some("/workspace/target/debug/")
            };
            json!({
                "stdout": r.stdout,
                "stderr": r.stderr,
                "exit_code": r.exit_code,
                "duration_ms": r.duration_ms,
                "artifact_path": artifact_path,
            })
        }
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn python_run(args: &Value) -> Value {
    let script = match args.get("script").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return json!({"error": "Missing required parameter: script"}),
    };

    let timeout = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(60);

    let requirements: Vec<&str> = args
        .get("requirements")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();

    // Validate requirement names (no shell injection)
    for req in &requirements {
        if req.contains(';') || req.contains('|') || req.contains('&') || req.contains('`') {
            return json!({"error": format!("Invalid requirement name: {}", req)});
        }
    }

    let mut parts = vec![
        "python3 -m venv /workspace/.venv 2>/dev/null || true".to_string(),
        ". /workspace/.venv/bin/activate".to_string(),
    ];

    if !requirements.is_empty() {
        parts.push(format!("pip install --quiet {}", requirements.join(" ")));
    }

    parts.push("python3 /dev/stdin".to_string());
    let full_cmd = parts.join(" && ");

    match docker::run_in_container(&["bash", "-c", &full_cmd], timeout, &[], Some(script)).await {
        Ok(r) => json!({
            "stdout": r.stdout,
            "stderr": r.stderr,
            "exit_code": r.exit_code,
            "duration_ms": r.duration_ms,
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn workspace_clear(_args: &Value) -> Value {
    // Deliberately destructive — must be invoked explicitly.
    match docker::run_in_container(
        &[
            "bash",
            "-c",
            "rm -rf /workspace/* /workspace/.[!.]* /workspace/..?* 2>/dev/null; echo cleared",
        ],
        60,
        &[],
        None,
    )
    .await
    {
        Ok(r) if r.exit_code == 0 => json!({ "status": "workspace cleared" }),
        Ok(r) => json!({
            "error": format!("clear failed (exit {}): {}", r.exit_code, r.stderr.trim()),
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

async fn git_clone(args: &Value) -> Value {
    let repo_url = match args.get("repo_url").and_then(|v| v.as_str()) {
        Some(u) => u,
        None => return json!({"error": "Missing required parameter: repo_url"}),
    };

    if let Err(e) = safety::validate_git_url(repo_url) {
        return json!({"error": format!("URL rejected: {}", e)});
    }

    let dest = args.get("dest").and_then(|v| v.as_str());

    let cmd = if let Some(dest) = dest {
        // Validate dest as a workspace subpath
        if dest.contains("..") || dest.starts_with('/') {
            return json!({"error": "dest must be a relative path without .."});
        }
        format!("git clone '{}' '/workspace/{}'", repo_url, dest)
    } else {
        format!("git clone '{}' /workspace/repo", repo_url)
    };

    match docker::run_in_container(&["bash", "-c", &cmd], 120, &[], None).await {
        Ok(r) => json!({
            "stdout": r.stdout,
            "stderr": r.stderr,
            "exit_code": r.exit_code,
            "duration_ms": r.duration_ms,
        }),
        Err(e) => json!({"error": e.to_string()}),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse_env_vars(args: &Value) -> Vec<(String, String)> {
    args.get("env")
        .and_then(|v| v.as_object())
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}
