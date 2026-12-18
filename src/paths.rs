use std::path::PathBuf;

/// Best-effort home directory without pulling in a crate.
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("TRING_CONFIG_DIR") {
        return PathBuf::from(v);
    }
    #[cfg(windows)]
    if let Some(v) = std::env::var_os("APPDATA") {
        return PathBuf::from(v).join("tring");
    }
    if let Some(v) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(v).join("tring");
    }
    home().join(".config").join("tring")
}

pub fn state_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("TRING_STATE_DIR") {
        return PathBuf::from(v);
    }
    #[cfg(windows)]
    if let Some(v) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(v).join("tring").join("state");
    }
    if let Some(v) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(v).join("tring");
    }
    home().join(".local").join("state").join("tring")
}

pub fn config_file() -> PathBuf {
    if let Some(v) = std::env::var_os("TRING_CONFIG") {
        return PathBuf::from(v);
    }
    config_dir().join("config.toml")
}

pub fn sounds_dir() -> PathBuf {
    config_dir().join("sounds")
}

pub fn sessions_dir() -> PathBuf {
    state_dir().join("sessions")
}

/// Expand a leading `~` the way a shell would. Returns the path unchanged otherwise.
pub fn expand_tilde(s: &str) -> PathBuf {
    if s == "~" {
        home()
    } else if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        home().join(rest)
    } else {
        PathBuf::from(s)
    }
}
