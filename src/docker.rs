use anyhow::{bail, Result};
use std::time::Instant;
use tokio::process::Command;

const DEFAULT_IMAGE: &str = "aiwander/sandbox:latest";
const DEFAULT_NETWORK: &str = "aiwander-sandbox";
const DEFAULT_VOLUME: &str = "aiwander_workspace";
const DEFAULT_MEMORY: &str = "2g";
const DEFAULT_CPUS: &str = "2";
const DEFAULT_PIDS: &str = "256";

/// Maximum allowed timeout in seconds (5 minutes).
const MAX_TIMEOUT_SECS: u64 = 300;

/// Result of a container execution.
pub struct ExecResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub container_id: String,
}

/// Run a command inside a sandboxed Docker container.
///
/// The container is ephemeral (`--rm`), resource-limited, and uses a read-only
/// root filesystem. The `/workspace` directory is a named Docker volume that
/// persists across invocations. `/tmp` is a tmpfs.
pub async fn run_in_container(
    args: &[&str],
    timeout_secs: u64,
    env_vars: &[(String, String)],
    stdin_data: Option<&str>,
) -> Result<ExecResult> {
    let timeout_secs = timeout_secs.min(MAX_TIMEOUT_SECS);
    let container_id = generate_container_name();
    let start = Instant::now();

    let mut cmd = Command::new("docker");
    cmd.arg("run")
        .arg("--rm")
        .arg("--name")
        .arg(&container_id)
        .arg("--memory")
        .arg(DEFAULT_MEMORY)
        .arg("--cpus")
        .arg(DEFAULT_CPUS)
        .arg("--pids-limit")
        .arg(DEFAULT_PIDS)
        .arg("--network")
        .arg(DEFAULT_NETWORK)
        .arg("--read-only")
        .arg("--tmpfs")
        .arg("/tmp:rw,size=512m")
        .arg("-v")
        .arg(format!("{}:/workspace", DEFAULT_VOLUME))
        // Cargo/pip caches go to the writable workspace volume
        .arg("-e")
        .arg("CARGO_HOME=/workspace/.cargo")
        .arg("-e")
        .arg("PIP_CACHE_DIR=/workspace/.pip-cache");

    // User-supplied environment variables
    for (k, v) in env_vars {
        // Reject env var keys that could override security-critical settings
        let key_lower = k.to_lowercase();
        if key_lower == "path"
            || key_lower == "ld_preload"
            || key_lower == "ld_library_path"
            || key_lower == "docker_host"
        {
            tracing::warn!("Rejected env var override: {}", k);
            continue;
        }
        cmd.arg("-e").arg(format!("{}={}", k, v));
    }

    if stdin_data.is_some() {
        cmd.arg("-i");
    }

    cmd.arg(DEFAULT_IMAGE);

    for arg in args {
        cmd.arg(arg);
    }

    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    if stdin_data.is_some() {
        cmd.stdin(std::process::Stdio::piped());
    } else {
        cmd.stdin(std::process::Stdio::null());
    }

    let mut child = cmd.spawn()?;

    // Write stdin if provided
    if let Some(data) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(data.as_bytes()).await;
            drop(stdin);
        }
    }

    // Wait with timeout
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs),
        child.wait_with_output(),
    )
    .await;

    match result {
        Ok(Ok(output)) => {
            let duration_ms = start.elapsed().as_millis() as u64;
            Ok(ExecResult {
                stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                exit_code: output.status.code().unwrap_or(-1),
                duration_ms,
                container_id,
            })
        }
        Ok(Err(e)) => bail!("Docker execution error: {}", e),
        Err(_) => {
            // Timeout — best-effort kill the container
            let _ = Command::new("docker")
                .args(["kill", &container_id])
                .output()
                .await;
            // Also try to remove it (--rm may not fire if we killed it)
            let _ = Command::new("docker")
                .args(["rm", "-f", &container_id])
                .output()
                .await;
            bail!(
                "Container execution timed out after {}s (container: {})",
                timeout_secs,
                container_id
            )
        }
    }
}

fn generate_container_name() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    // Include PID for uniqueness when multiple servers run concurrently
    format!("mcp-exec-{}-{:x}", std::process::id(), nanos)
}
