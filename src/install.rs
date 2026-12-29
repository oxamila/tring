use std::path::{Path, PathBuf};

/// How this `tring` binary was installed. Used only to print the right manual upgrade
/// command; tring never runs a package manager or replaces its own binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMethod {
    Npm,
    Bun,
    Pnpm,
    Yarn,
    Cargo,
    Homebrew,
    Scoop,
    Winget,
    Chocolatey,
    Nix,
    DevBuild,
    System,
    ReleaseArchive,
}

impl InstallMethod {
    pub fn label(self) -> &'static str {
        match self {
            InstallMethod::Npm => "npm",
            InstallMethod::Bun => "bun",
            InstallMethod::Pnpm => "pnpm",
            InstallMethod::Yarn => "yarn",
            InstallMethod::Cargo => "cargo",
            InstallMethod::Homebrew => "homebrew",
            InstallMethod::Scoop => "scoop",
            InstallMethod::Winget => "winget",
            InstallMethod::Chocolatey => "chocolatey",
            InstallMethod::Nix => "nix",
            InstallMethod::DevBuild => "development build",
            InstallMethod::System => "system/manual",
            InstallMethod::ReleaseArchive => "release archive",
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstallInfo {
    pub method: InstallMethod,
    pub display: String,
}

/// Inspect the running binary. `TRING_INSTALL_METHOD` is set by the npm launcher, which knows
/// whether it was started by npm, Bun, pnpm or yarn; path heuristics cover direct invocations.
pub fn detect() -> InstallInfo {
    let path = std::env::current_exe()
        .ok()
        .map(|p| p.canonicalize().unwrap_or(p))
        .unwrap_or_else(|| PathBuf::from("tring"));
    let method = classify(&path, std::env::var("TRING_INSTALL_METHOD").ok().as_deref());
    let display = display_path(&path, &crate::paths::home());
    InstallInfo { method, display }
}

/// The exact command a user should run. `None` means the binary is not owned by a package
/// manager and must be replaced manually from a release archive.
#[cfg_attr(not(feature = "update"), allow(dead_code))]
pub fn upgrade_command(method: InstallMethod, version: &str, features: &str) -> Option<String> {
    let version = version.trim().trim_start_matches('v');
    let feature_arg = {
        let features = features.trim();
        if features.is_empty() {
            String::new()
        } else {
            format!(" --features {features}")
        }
    };
    Some(match method {
        InstallMethod::Npm => format!("npm i -g @oxamila/tring@{version}"),
        InstallMethod::Bun => format!("bun add -g @oxamila/tring@{version}"),
        InstallMethod::Pnpm => format!("pnpm add -g @oxamila/tring@{version}"),
        InstallMethod::Yarn => format!("yarn global add @oxamila/tring@{version}"),
        InstallMethod::Cargo => format!(
            "cargo install --git https://github.com/oxamila/tring --tag v{version} --locked --force{feature_arg}"
        ),
        InstallMethod::Homebrew => "brew upgrade tring".into(),
        InstallMethod::Scoop => "scoop update tring".into(),
        InstallMethod::Winget => "winget upgrade oxamila.tring".into(),
        InstallMethod::Chocolatey => "choco upgrade tring".into(),
        InstallMethod::Nix => "nix profile upgrade tring".into(),
        InstallMethod::DevBuild => format!("cargo build --release{feature_arg}"),
        InstallMethod::System | InstallMethod::ReleaseArchive => return None,
    })
}

/// Command that removes the binary for this install method; `None` means manual removal.
pub fn uninstall_command(method: InstallMethod) -> Option<String> {
    Some(match method {
        InstallMethod::Npm => "npm uninstall -g @oxamila/tring".into(),
        InstallMethod::Bun => "bun remove -g @oxamila/tring".into(),
        InstallMethod::Pnpm => "pnpm remove -g @oxamila/tring".into(),
        InstallMethod::Yarn => "yarn global remove @oxamila/tring".into(),
        InstallMethod::Cargo => "cargo uninstall tring".into(),
        InstallMethod::Homebrew => "brew uninstall tring".into(),
        InstallMethod::Scoop => "scoop uninstall tring".into(),
        InstallMethod::Winget => "winget uninstall oxamila.tring".into(),
        InstallMethod::Chocolatey => "choco uninstall tring".into(),
        InstallMethod::Nix => "nix profile remove tring".into(),
        InstallMethod::DevBuild => "cargo clean".into(),
        InstallMethod::System | InstallMethod::ReleaseArchive => return None,
    })
}

/// Feature list of the running binary, so the printed cargo command keeps the same build.
#[cfg_attr(not(feature = "update"), allow(dead_code))]
pub fn current_features() -> String {
    let mut features = Vec::new();
    if cfg!(feature = "http") {
        features.push("http");
    }
    if cfg!(feature = "serial") {
        features.push("serial");
    }
    if cfg!(feature = "overlay") {
        features.push("overlay");
    }
    if cfg!(feature = "tray") {
        features.push("tray");
    }
    if cfg!(feature = "update") {
        features.push("update");
    }
    features.join(",")
}

fn clean_path(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

fn display_path(path: &Path, home: &Path) -> String {
    let path = clean_path(path);
    let home = clean_path(home);
    if path.eq_ignore_ascii_case(&home) {
        return "~".into();
    }
    let sep = std::path::MAIN_SEPARATOR;
    let prefix = format!("{home}{sep}");
    let lower_path = path.to_ascii_lowercase();
    let lower_prefix = prefix.to_ascii_lowercase();
    if let Some(rest) = lower_path.strip_prefix(&lower_prefix) {
        let rest = &path[path.len() - rest.len()..];
        return format!("~{sep}{rest}");
    }
    path
}

fn parse_method(value: &str) -> Option<InstallMethod> {
    match value.trim().to_ascii_lowercase().as_str() {
        "npm" => Some(InstallMethod::Npm),
        "bun" => Some(InstallMethod::Bun),
        "pnpm" => Some(InstallMethod::Pnpm),
        "yarn" => Some(InstallMethod::Yarn),
        "cargo" => Some(InstallMethod::Cargo),
        "brew" | "homebrew" => Some(InstallMethod::Homebrew),
        "scoop" => Some(InstallMethod::Scoop),
        "winget" => Some(InstallMethod::Winget),
        "choco" | "chocolatey" => Some(InstallMethod::Chocolatey),
        "nix" => Some(InstallMethod::Nix),
        "dev" | "devbuild" | "dev-build" => Some(InstallMethod::DevBuild),
        "system" => Some(InstallMethod::System),
        "archive" | "release" | "release-archive" => Some(InstallMethod::ReleaseArchive),
        _ => None,
    }
}

fn classify(path: &Path, override_method: Option<&str>) -> InstallMethod {
    if let Some(method) = override_method.and_then(parse_method) {
        return method;
    }
    let path = clean_path(path).replace('\\', "/").to_ascii_lowercase();
    if path.contains("/node_modules") {
        if path.contains("/.bun/") || path.contains("/bun/install/") {
            return InstallMethod::Bun;
        }
        if path.contains("/.pnpm/") || path.contains("/pnpm/") {
            return InstallMethod::Pnpm;
        }
        if path.contains("/.yarn/") || path.contains("/yarn/") {
            return InstallMethod::Yarn;
        }
        return InstallMethod::Npm;
    }
    if path.contains("/.cargo/bin/") || path.contains("/cargo/bin/") {
        return InstallMethod::Cargo;
    }
    if path.contains("/cellar/") || path.contains("/homebrew/") {
        return InstallMethod::Homebrew;
    }
    if path.contains("/scoop/apps/") {
        return InstallMethod::Scoop;
    }
    if path.contains("/winget/packages/") {
        return InstallMethod::Winget;
    }
    if path.contains("/chocolatey/") {
        return InstallMethod::Chocolatey;
    }
    if path.starts_with("/nix/store/") {
        return InstallMethod::Nix;
    }
    if path.contains("/target/debug/") || path.contains("/target/release/") {
        return InstallMethod::DevBuild;
    }
    if path.starts_with("/usr/bin/")
        || path.starts_with("/usr/local/bin/")
        || path.starts_with("/opt/")
        || path.contains("/program files/")
        || path.contains("/programdata/")
    {
        return InstallMethod::System;
    }
    InstallMethod::ReleaseArchive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_installs() {
        let cases = [
            ("/home/<user>/.cargo/bin/tring", InstallMethod::Cargo),
            (
                r"C:\Users\<user>\.cargo\bin\tring.exe",
                InstallMethod::Cargo,
            ),
            (
                "/home/<user>/.npm-global/lib/node_modules/@oxamila/tring/bin/tring.js",
                InstallMethod::Npm,
            ),
            (
                "/home/<user>/.bun/install/global/node_modules/@oxamila/tring/bin/tring.js",
                InstallMethod::Bun,
            ),
            (
                "/home/<user>/.local/share/pnpm/global/5/node_modules/@oxamila/tring/bin/tring.js",
                InstallMethod::Pnpm,
            ),
            (
                "/home/<user>/.config/yarn/global/node_modules/@oxamila/tring/bin/tring.js",
                InstallMethod::Yarn,
            ),
            (
                "/opt/homebrew/Cellar/tring/0.2.2/bin/tring",
                InstallMethod::Homebrew,
            ),
            (
                r"C:\Users\<user>\scoop\apps\tring\current\tring.exe",
                InstallMethod::Scoop,
            ),
            (
                r"C:\Users\<user>\AppData\Local\Microsoft\WinGet\Packages\tring\tring.exe",
                InstallMethod::Winget,
            ),
            (
                r"C:\ProgramData\chocolatey\lib\tring\tring.exe",
                InstallMethod::Chocolatey,
            ),
            ("/nix/store/abc-tring/bin/tring", InstallMethod::Nix),
            (
                r"D:\programs\tring\target\release\tring.exe",
                InstallMethod::DevBuild,
            ),
            ("/usr/local/bin/tring", InstallMethod::System),
            ("/home/<user>/bin/tring", InstallMethod::ReleaseArchive),
        ];
        for (path, expected) in cases {
            assert_eq!(classify(Path::new(path), None), expected, "{path}");
        }
    }

    #[test]
    fn env_override_wins() {
        assert_eq!(
            classify(Path::new("/home/<user>/bin/tring"), Some("bun")),
            InstallMethod::Bun
        );
        assert_eq!(
            classify(Path::new("/home/<user>/.cargo/bin/tring"), Some("npm")),
            InstallMethod::Npm
        );
    }

    #[test]
    fn upgrade_commands_are_manual() {
        assert_eq!(
            upgrade_command(InstallMethod::Npm, "0.3.0", "http"),
            Some("npm i -g @oxamila/tring@0.3.0".into())
        );
        assert_eq!(
            upgrade_command(InstallMethod::Bun, "v0.3.0-beta.1", ""),
            Some("bun add -g @oxamila/tring@0.3.0-beta.1".into())
        );
        assert!(
            upgrade_command(InstallMethod::Cargo, "0.3.0", "http,update")
                .unwrap()
                .contains("--features http,update")
        );
        assert_eq!(
            upgrade_command(InstallMethod::ReleaseArchive, "0.3.0", ""),
            None
        );
        assert_eq!(upgrade_command(InstallMethod::System, "0.3.0", ""), None);
    }

    #[test]
    fn display_path_replaces_home() {
        let home = PathBuf::from("/home/<user>");
        let path = home.join(".cargo").join("bin").join("tring");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            display_path(&path, &home),
            format!("~{sep}.cargo{sep}bin{sep}tring")
        );
        assert_eq!(display_path(&home, &home), "~");
        let sibling = PathBuf::from("/home/<user>2/tring");
        assert_eq!(display_path(&sibling, &home), sibling.to_string_lossy());
    }

    #[test]
    fn parses_method_overrides_and_ignores_unknown_values() {
        for (raw, expected) in [
            ("npm", InstallMethod::Npm),
            ("BUN", InstallMethod::Bun),
            ("pnpm", InstallMethod::Pnpm),
            ("yarn", InstallMethod::Yarn),
            ("cargo", InstallMethod::Cargo),
            ("brew", InstallMethod::Homebrew),
            ("homebrew", InstallMethod::Homebrew),
            ("scoop", InstallMethod::Scoop),
            ("winget", InstallMethod::Winget),
            ("choco", InstallMethod::Chocolatey),
            ("nix", InstallMethod::Nix),
            ("dev", InstallMethod::DevBuild),
            ("archive", InstallMethod::ReleaseArchive),
        ] {
            assert_eq!(parse_method(raw), Some(expected), "{raw}");
        }
        assert_eq!(parse_method("unknown"), None);
        assert_eq!(
            classify(Path::new("/usr/bin/tring"), Some("unknown")),
            InstallMethod::System
        );
    }

    #[test]
    fn every_managed_install_prints_a_command_and_manual_ones_do_not() {
        let managed = [
            (InstallMethod::Npm, "npm"),
            (InstallMethod::Bun, "bun"),
            (InstallMethod::Pnpm, "pnpm"),
            (InstallMethod::Yarn, "yarn"),
            (InstallMethod::Cargo, "cargo"),
            (InstallMethod::Homebrew, "brew"),
            (InstallMethod::Scoop, "scoop"),
            (InstallMethod::Winget, "winget"),
            (InstallMethod::Chocolatey, "choco"),
            (InstallMethod::Nix, "nix"),
            (InstallMethod::DevBuild, "cargo build"),
        ];
        for (method, expected) in managed {
            let command = upgrade_command(method, "v1.2.3", "http").unwrap();
            assert!(command.contains(expected), "{method:?}: {command}");
            assert!(!command.contains("vv"), "{method:?}: {command}");
            assert!(!command.contains('\n'), "{method:?}: {command}");
            assert!(!method.label().is_empty());
        }
        assert_eq!(
            upgrade_command(InstallMethod::ReleaseArchive, "1.2.3", "http"),
            None
        );
        assert_eq!(
            upgrade_command(InstallMethod::System, "1.2.3", "http"),
            None
        );
        assert_eq!(current_features().is_empty(), {
            !(cfg!(feature = "http")
                || cfg!(feature = "serial")
                || cfg!(feature = "overlay")
                || cfg!(feature = "tray")
                || cfg!(feature = "update"))
        });
    }

    #[test]
    fn uninstall_commands_match_package_managers() {
        let managed = [
            (InstallMethod::Npm, "npm uninstall -g @oxamila/tring"),
            (InstallMethod::Bun, "bun remove -g @oxamila/tring"),
            (InstallMethod::Pnpm, "pnpm remove -g @oxamila/tring"),
            (InstallMethod::Yarn, "yarn global remove @oxamila/tring"),
            (InstallMethod::Cargo, "cargo uninstall tring"),
            (InstallMethod::Homebrew, "brew uninstall tring"),
            (InstallMethod::Scoop, "scoop uninstall tring"),
            (InstallMethod::Winget, "winget uninstall oxamila.tring"),
            (InstallMethod::Chocolatey, "choco uninstall tring"),
            (InstallMethod::Nix, "nix profile remove tring"),
            (InstallMethod::DevBuild, "cargo clean"),
        ];
        for (method, expected) in managed {
            assert_eq!(uninstall_command(method).as_deref(), Some(expected));
        }
        assert_eq!(uninstall_command(InstallMethod::ReleaseArchive), None);
        assert_eq!(uninstall_command(InstallMethod::System), None);
    }
}
