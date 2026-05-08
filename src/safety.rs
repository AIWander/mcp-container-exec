use anyhow::{bail, Result};

/// Commands blocked at the word level (defense-in-depth; container has no docker binary).
const BLOCKED_WORDS: &[&str] = &[
    "docker", "kubectl", "nsenter", "chroot", "unshare", "mount", "umount",
];

/// Path substrings that must never appear in commands.
const BLOCKED_PATH_PATTERNS: &[&str] = &[
    "/var/run/docker.sock",
    "/proc/1/root",
    "/proc/sysrq-trigger",
    "/dev/sd",
    "/dev/vd",
];

/// Allowed git hosts (whitelist).
const ALLOWED_GIT_HOSTS: &[&str] = &[
    "https://github.com/",
    "https://gitlab.com/",
    "https://bitbucket.org/",
    "https://codeberg.org/",
    "https://sr.ht/",
];

/// Validate that a path is safely under /workspace.
///
/// Rejects `..` traversal, absolute paths outside /workspace, and null bytes.
pub fn validate_workspace_path(path: &str) -> Result<String> {
    let path = path.trim();

    if path.is_empty() {
        bail!("Path cannot be empty");
    }

    if path.contains('\0') {
        bail!("Null bytes not allowed in path");
    }

    // Reject any component that is exactly ".."
    for component in path.split('/') {
        if component == ".." {
            bail!("Path traversal (..) not allowed");
        }
    }

    let normalized = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/workspace/{}", path)
    };

    if !normalized.starts_with("/workspace/") && normalized != "/workspace" {
        bail!("Path must be under /workspace, got: {}", normalized);
    }

    for blocked in BLOCKED_PATH_PATTERNS {
        if normalized.contains(blocked) {
            bail!("Blocked path pattern: {}", blocked);
        }
    }

    Ok(normalized)
}

/// Sanitize a shell command (defense-in-depth).
///
/// The container itself is the primary sandbox. This rejects known-dangerous
/// patterns as an extra layer.
pub fn sanitize_command(command: &str) -> Result<()> {
    let lower = command.to_lowercase();

    // Tokenize on non-alphanumeric boundaries for word-level checks.
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .filter(|t| !t.is_empty())
        .collect();

    for blocked in BLOCKED_WORDS {
        if tokens.iter().any(|t| t == blocked) {
            bail!("Blocked command pattern: '{}'", blocked);
        }
    }

    // Path-level substring checks.
    for blocked in BLOCKED_PATH_PATTERNS {
        if lower.contains(blocked) {
            bail!("Blocked path access: '{}'", blocked);
        }
    }

    Ok(())
}

/// Validate a git clone URL using a host whitelist.
///
/// Only HTTPS to known public forges is allowed. No SSH, no git:// protocol,
/// no embedded credentials, no query strings.
pub fn validate_git_url(url: &str) -> Result<()> {
    let url = url.trim();

    if !url.starts_with("https://") {
        bail!("Only HTTPS URLs are allowed, got: {}", url);
    }

    let allowed = ALLOWED_GIT_HOSTS.iter().any(|host| url.starts_with(host));
    if !allowed {
        bail!(
            "Git host not in allowlist. Allowed: {:?}",
            ALLOWED_GIT_HOSTS
        );
    }

    if url.contains('@') {
        bail!("Credentials in URL not allowed");
    }

    if url.contains('?') || url.contains('#') {
        bail!("Query strings and fragments not allowed in git URL");
    }

    // Reject shell metacharacters in the URL itself
    for c in ['|', ';', '&', '`', '$', '(', ')', '{', '}', '<', '>'] {
        if url.contains(c) {
            bail!("Shell metacharacter '{}' not allowed in URL", c);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Path validation ----

    #[test]
    fn valid_workspace_path() {
        assert_eq!(
            validate_workspace_path("/workspace/src/main.rs").unwrap(),
            "/workspace/src/main.rs"
        );
    }

    #[test]
    fn relative_path_gets_prefixed() {
        assert_eq!(
            validate_workspace_path("src/main.rs").unwrap(),
            "/workspace/src/main.rs"
        );
    }

    #[test]
    fn workspace_root_is_valid() {
        assert_eq!(validate_workspace_path("/workspace").unwrap(), "/workspace");
    }

    #[test]
    fn traversal_rejected() {
        assert!(validate_workspace_path("../../../etc/passwd").is_err());
    }

    #[test]
    fn traversal_mid_path_rejected() {
        assert!(validate_workspace_path("/workspace/../etc/passwd").is_err());
    }

    #[test]
    fn absolute_outside_workspace_rejected() {
        assert!(validate_workspace_path("/etc/passwd").is_err());
    }

    #[test]
    fn null_byte_rejected() {
        assert!(validate_workspace_path("/workspace/foo\0bar").is_err());
    }

    #[test]
    fn empty_path_rejected() {
        assert!(validate_workspace_path("").is_err());
    }

    #[test]
    fn blocked_path_pattern_rejected() {
        assert!(validate_workspace_path("/var/run/docker.sock").is_err());
    }

    #[test]
    fn workspace_prefix_attack_rejected() {
        // "/workspacefoo" should fail — must be /workspace or /workspace/...
        assert!(validate_workspace_path("/workspacefoo").is_err());
    }

    // ---- Command sanitization ----

    #[test]
    fn normal_command_allowed() {
        assert!(sanitize_command("cargo build --release").is_ok());
    }

    #[test]
    fn python_command_allowed() {
        assert!(sanitize_command("python3 -c 'print(1+1)'").is_ok());
    }

    #[test]
    fn docker_command_blocked() {
        assert!(sanitize_command("docker ps").is_err());
    }

    #[test]
    fn kubectl_blocked() {
        assert!(sanitize_command("kubectl get pods").is_err());
    }

    #[test]
    fn nsenter_blocked() {
        assert!(sanitize_command("nsenter --target 1 --mount").is_err());
    }

    #[test]
    fn docker_sock_blocked() {
        assert!(sanitize_command(
            "curl --unix-socket /var/run/docker.sock http://localhost/containers/json"
        )
        .is_err());
    }

    #[test]
    fn mount_blocked() {
        assert!(sanitize_command("mount /dev/sda1 /mnt").is_err());
    }

    #[test]
    fn compound_with_docker_blocked() {
        assert!(sanitize_command("ls && docker run alpine").is_err());
    }

    // ---- URL validation ----

    #[test]
    fn valid_github_url() {
        assert!(validate_git_url("https://github.com/user/repo.git").is_ok());
    }

    #[test]
    fn valid_gitlab_url() {
        assert!(validate_git_url("https://gitlab.com/user/repo.git").is_ok());
    }

    #[test]
    fn ssh_url_rejected() {
        assert!(validate_git_url("git@github.com:user/repo.git").is_err());
    }

    #[test]
    fn git_protocol_rejected() {
        assert!(validate_git_url("git://github.com/user/repo.git").is_err());
    }

    #[test]
    fn unknown_host_rejected() {
        assert!(validate_git_url("https://evil.com/repo.git").is_err());
    }

    #[test]
    fn credentials_in_url_rejected() {
        assert!(validate_git_url("https://user:pass@github.com/repo.git").is_err());
    }

    #[test]
    fn query_string_rejected() {
        assert!(validate_git_url("https://github.com/user/repo?ref=evil").is_err());
    }

    #[test]
    fn shell_metachar_in_url_rejected() {
        assert!(validate_git_url("https://github.com/user/repo;rm -rf /").is_err());
    }
}
