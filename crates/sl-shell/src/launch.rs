//! Launch commands shared by every platform: what a (possibly forwarded) start of
//! the browser asks the running instance to do, and the URL check applied to
//! anything coming from the command line or another process.

/// What a launch asks the running browser to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchCommand {
    OpenUrl(String),
    NewCard,
    PrivateSpace,
}

/// Commands accepted per launch.
pub const MAX_COMMANDS: usize = 16;
/// Longest accepted URL.
pub const MAX_URL: usize = 8 * 1024;

impl LaunchCommand {
    /// The contract event payload (`shell.launch`).
    pub fn to_ipc(&self) -> sl_ipc::ShellLaunch {
        match self {
            Self::OpenUrl(url) => sl_ipc::ShellLaunch::OpenUrl { url: url.clone() },
            Self::NewCard => sl_ipc::ShellLaunch::NewCard,
            Self::PrivateSpace => sl_ipc::ShellLaunch::PrivateSpace,
        }
    }
}

/// Accepts only `http://host…` / `https://host…` (scheme case-insensitive,
/// lower-cased), no whitespace/control characters, no userinfo, bounded length.
/// Surrounding quotes are stripped. The bridge validates again on `tile.create`.
pub fn validate_url(s: &str) -> Option<String> {
    let s = s.trim().trim_matches('"').trim();
    if s.is_empty() || s.len() > MAX_URL || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = s.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    Some(format!("{scheme}://{rest}"))
}

/// Plain argument list (`<url>...`, `--new-card`, `--private-space`) -> commands.
/// Unknown flags are ignored; at most [`MAX_COMMANDS`].
#[cfg_attr(windows, allow(dead_code))] // Windows parses its own command line (`system_integration`)
pub fn parse_args<S: AsRef<str>>(args: &[S]) -> Vec<LaunchCommand> {
    let mut cmds = Vec::new();
    for a in args {
        let a = a.as_ref();
        match a {
            "--new-card" => cmds.push(LaunchCommand::NewCard),
            "--private-space" => cmds.push(LaunchCommand::PrivateSpace),
            s if s.starts_with('-') => {}
            s => match validate_url(s) {
                Some(u) => cmds.push(LaunchCommand::OpenUrl(u)),
                None => tracing::warn!("argumento ignorado (solo http/https): {s:.120}"),
            },
        }
        if cmds.len() >= MAX_COMMANDS {
            break;
        }
    }
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args() {
        let v = parse_args(&["https://a.com", "--new-card", "--weird", "file:///etc", "--private-space"]);
        assert_eq!(
            v,
            vec![LaunchCommand::OpenUrl("https://a.com".into()), LaunchCommand::NewCard, LaunchCommand::PrivateSpace]
        );
        let many: Vec<String> = (0..40).map(|i| format!("https://a{i}.com")).collect();
        assert_eq!(parse_args(&many).len(), MAX_COMMANDS);
    }

    #[test]
    fn urls() {
        assert_eq!(validate_url("HTTPS://a.com/x").as_deref(), Some("https://a.com/x"));
        for bad in ["javascript:alert(1)", "https://u@a.com", "https:// a.com", "ftp://a.com", "https://"] {
            assert_eq!(validate_url(bad), None, "{bad}");
        }
    }
}
