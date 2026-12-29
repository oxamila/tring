//! Register `tring tray` to start when the user logs in.
//!
//! Registration is always explicit (the tray menu checkbox, `tring tray --install-startup`,
//! or `tring tray --uninstall-startup`). No file or registry key is written by normal commands
//! or event hooks.

use std::path::{Path, PathBuf};

#[cfg(all(unix, feature = "tray"))]
use crate::event::write_atomic;
#[cfg(unix)]
use crate::paths;

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "tring";

/// Current executable, used as the startup command target.
#[cfg(feature = "tray")]
fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("cannot locate tring executable: {e}"))
}

#[cfg(all(unix, feature = "tray"))]
fn write_startup_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    write_atomic(path, content.as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(unix)]
fn remove_startup_file(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
    }
}

/// Windows autorun value. Kept platform-independent so all targets can test it.
#[allow(dead_code)]
fn windows_run_value(exe: &Path) -> String {
    format!("\"{}\" tray", exe.display())
}

/// Quote one argument for a freedesktop `.desktop` `Exec=` line.
#[allow(dead_code)]
fn desktop_exec_arg(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\''
                        | '\\'
                        | '$'
                        | '`'
                        | ';'
                        | '&'
                        | '|'
                        | '<'
                        | '>'
                        | '('
                        | ')'
                        | '*'
                        | '?'
                        | '['
                        | ']'
                        | '~'
                        | '#'
                        | '%'
                )
        });
    let escaped = value.replace('%', "%%");
    if !needs_quotes {
        return escaped;
    }
    let mut out = String::from("\"");
    for c in escaped.chars() {
        if matches!(c, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

#[allow(dead_code)]
fn desktop_entry(exe: &Path) -> String {
    let exe = exe.to_string_lossy();
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=tring tray\n\
         Comment=Coding-agent status indicator tray menu\n\
         Exec={} tray\n\
         Terminal=false\n\
         Hidden=false\n\
         X-GNOME-Autostart-enabled=true\n",
        desktop_exec_arg(&exe)
    )
}

#[allow(dead_code)]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[allow(dead_code)]
fn launch_agent_plist(exe: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>dev.tring.tray</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
    <string>tray</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#,
        xml_escape(&exe.to_string_lossy())
    )
}

#[allow(dead_code)]
fn mac_launch_agent_path_in(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join("dev.tring.tray.plist")
}

#[allow(dead_code)]
fn linux_desktop_path_in(config_home: &Path) -> PathBuf {
    config_home.join("autostart").join("tring-tray.desktop")
}

#[cfg(target_os = "macos")]
fn startup_file() -> PathBuf {
    mac_launch_agent_path_in(&paths::home())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn startup_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| paths::home().join(".config"));
    linux_desktop_path_in(&base)
}

#[cfg(windows)]
fn run_reg(args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| format!("cannot run reg.exe: {e}"))
}

#[cfg(windows)]
fn reg_error(out: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let msg = stderr.trim();
    let msg = if msg.is_empty() { stdout.trim() } else { msg };
    if msg.is_empty() {
        format!("reg.exe exited with {}", out.status)
    } else {
        msg.to_string()
    }
}

/// Human-readable location of the login entry, for diagnostics and uninstall output.
pub fn location() -> String {
    #[cfg(windows)]
    {
        format!("{RUN_KEY}\\{RUN_VALUE}")
    }
    #[cfg(any(target_os = "macos", all(unix, not(target_os = "macos"))))]
    {
        startup_file().display().to_string()
    }
    #[cfg(not(any(windows, unix)))]
    {
        "unsupported on this OS".to_string()
    }
}

/// True when the current user has a `tring tray` login entry.
pub fn is_enabled() -> bool {
    #[cfg(windows)]
    {
        match run_reg(&["query", RUN_KEY, "/v", RUN_VALUE]) {
            Ok(out) => out.status.success(),
            Err(_) => false,
        }
    }
    #[cfg(any(target_os = "macos", all(unix, not(target_os = "macos"))))]
    {
        startup_file().is_file()
    }
    #[cfg(not(any(windows, unix)))]
    {
        false
    }
}

#[cfg(all(windows, feature = "tray"))]
fn enable_platform(exe: &Path) -> Result<(), String> {
    let value = windows_run_value(exe);
    let out = run_reg(&[
        "add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &value, "/f",
    ])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "cannot register startup entry: {}",
            reg_error(&out)
        ))
    }
}

#[cfg(windows)]
fn disable_platform() -> Result<(), String> {
    if !is_enabled() {
        return Ok(());
    }
    let out = run_reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("cannot remove startup entry: {}", reg_error(&out)))
    }
}

/// Register `tring tray` to start at login.
#[cfg(feature = "tray")]
pub fn enable() -> Result<(), String> {
    let exe = current_exe()?;
    #[cfg(windows)]
    {
        enable_platform(&exe)
    }
    #[cfg(target_os = "macos")]
    {
        write_startup_file(&startup_file(), &launch_agent_plist(&exe))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        write_startup_file(&startup_file(), &desktop_entry(&exe))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = exe;
        Err("start-at-login is not supported on this operating system".into())
    }
}

/// Remove the login entry. Succeeds when it was not registered.
pub fn disable() -> Result<(), String> {
    #[cfg(windows)]
    {
        disable_platform()
    }
    #[cfg(any(target_os = "macos", all(unix, not(target_os = "macos"))))]
    {
        remove_startup_file(&startup_file())
    }
    #[cfg(not(any(windows, unix)))]
    {
        Err("start-at-login is not supported on this operating system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_quotes_awkward_paths() {
        let path = Path::new("/home/<user> space/bin/tring $x");
        let entry = desktop_entry(path);
        assert!(entry.contains("Type=Application"));
        assert!(entry.contains("Terminal=false"));
        assert!(
            entry.contains("Exec=\"/home/<user> space/bin/tring \\$x\" tray"),
            "{entry}"
        );
        // Simple paths stay unquoted.
        let simple = desktop_entry(Path::new("/usr/local/bin/tring"));
        assert!(
            simple.contains("Exec=/usr/local/bin/tring tray"),
            "{simple}"
        );
        // Percent signs are escaped for the desktop entry field-code parser.
        let pct = desktop_entry(Path::new("/opt/100%/tring"));
        assert!(pct.contains("100%%"), "{pct}");
    }

    #[test]
    fn launch_agent_is_valid_xml_and_escapes_paths() {
        let plist = launch_agent_plist(Path::new("/Users/a&b/<tring>/tring"));
        assert!(plist.starts_with("<?xml version=\"1.0\""));
        assert!(plist.contains("dev.tring.tray"));
        assert!(plist.contains("/Users/a&amp;b/&lt;tring&gt;/tring"));
        assert!(plist.contains("<string>tray</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains("</plist>"));
    }

    #[test]
    fn windows_run_value_quotes_executable_and_passes_tray() {
        let value = windows_run_value(Path::new(r"C:\Program Files\tring\tring.exe"));
        assert_eq!(value, r#""C:\Program Files\tring\tring.exe" tray"#);
    }

    #[test]
    fn default_registration_paths_are_platform_conventional() {
        let home = Path::new("/home/<user>");
        assert_eq!(
            mac_launch_agent_path_in(home),
            home.join("Library/LaunchAgents/dev.tring.tray.plist")
        );
        assert_eq!(
            linux_desktop_path_in(&home.join(".config")),
            home.join(".config/autostart/tring-tray.desktop")
        );
    }
}
