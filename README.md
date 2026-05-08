# mcp-container-exec

Sandboxed code execution MCP server for agentic AI on AMD silicon.

An MCP-using AI agent can run shell commands, read/write files, and build Rust/Python code inside an ephemeral Docker container with strict resource limits and network isolation. The host droplet is never at risk — every tool invocation runs in a disposable sandbox.

## Architecture

```
AI Agent  <--MCP/STDIO-->  mcp-container-exec  --docker run-->  aiwander/sandbox container
                             (host binary)                        (ephemeral, --rm)
                                                                  - 2 GB RAM limit
                                                                  - 2 CPU limit
                                                                  - 256 PID limit
                                                                  - read-only rootfs
                                                                  - /workspace persists via Docker volume
                                                                  - /tmp is tmpfs (512 MB)
```

## Install

```bash
# 1. Build the MCP server binary
cargo build --release

# 2. Build the sandbox Docker image (~5 min, downloads Rust + Node + Python)
bash scripts/build-image.sh

# 3. Set up the isolated network (one-time, requires sudo for iptables)
sudo bash scripts/setup-network.sh

# 4. Create the workspace volume
docker volume create aiwander_workspace
```

## MCP Config

Add to your `mcpconfig.toml`:

```toml
[[mcp_servers]]
name = "container-exec"
command = "/path/to/mcp-container-exec"
transport = "stdio"
```

## Tools

| Tool | Description |
|------|-------------|
| `shell_exec` | Run `bash -c <command>` in sandbox. Returns stdout, stderr, exit_code, duration_ms. |
| `read_file` | Read a file from `/workspace`. Path-validated. |
| `write_file` | Write content to `/workspace`. Returns bytes_written + sha256. |
| `list_workspace` | List files/dirs with configurable depth. |
| `cargo_build` | Build a Rust project. Convenience wrapper for `cargo build`. |
| `python_run` | Run Python script, optionally install pip requirements first. |
| `workspace_clear` | Wipe `/workspace`. Must be explicitly invoked. |
| `git_clone` | Clone a repo (HTTPS only, host whitelist enforced). |

## Security

### What's blocked

- **Private network access**: iptables rules on the `aiwander-sandbox` bridge block all RFC 1918 (10/8, 172.16/12, 192.168/16), link-local (169.254/16), and loopback (127/8) traffic from containers.
- **Docker escape**: No Docker socket mounted. Container runs as non-root user `coder` (uid 1000). `docker`, `kubectl`, `nsenter`, `chroot`, `mount` commands are rejected by the command sanitizer (defense-in-depth).
- **Path traversal**: All file operations validate paths are under `/workspace`. `..` components, null bytes, and symlinks outside workspace are rejected.
- **Git URL injection**: Only HTTPS URLs to whitelisted hosts (GitHub, GitLab, Bitbucket, Codeberg, sr.ht). No SSH, no credentials in URL, no shell metacharacters.
- **Resource exhaustion**: Containers are limited to 2 GB RAM, 2 CPUs, 256 PIDs. Tool timeout defaults to 60s (max 300s). Timed-out containers are force-killed.
- **Environment variable override**: `PATH`, `LD_PRELOAD`, `LD_LIBRARY_PATH`, and `DOCKER_HOST` cannot be overridden via the `env` parameter.
- **Read-only rootfs**: Container filesystem is read-only except `/workspace` (Docker volume) and `/tmp` (tmpfs, 512 MB).

### What's allowed

- Outbound HTTPS/HTTP/DNS to public IP addresses (so `cargo` can fetch crates, `pip` can install packages, `git` can clone).
- Full read/write to `/workspace` (persists across invocations via named Docker volume).
- Full read/write to `/tmp` (ephemeral per container, 512 MB tmpfs).

### Known gaps

- **Symlink validation**: Path validation checks for `..` but does not resolve symlinks inside the container before access. A malicious symlink already present in `/workspace` could theoretically point outside. Mitigation: container rootfs is read-only, so creating symlinks to host paths has no effect — the targets don't exist inside the container.
- **Command sanitizer bypass**: The word-level command filter is defense-in-depth. A sufficiently creative encoding (base64, hex escapes) could bypass it. The primary sandbox is the container itself.

## Tests

```bash
# Unit tests (always, no Docker needed)
cargo test

# Integration tests (requires Docker + image + network)
RUN_INTEGRATION_TESTS=1 cargo test --test integration
```

## Cleanup

```bash
sudo bash scripts/teardown.sh
```

## License

MIT - Joseph Wander
