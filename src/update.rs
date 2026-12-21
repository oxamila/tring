//! Version, install-method and update reporting.
//!
//! tring never downloads or replaces its own binary. `tring update` only prints the exact
//! command for the package manager that owns the current binary. Network access happens only
//! when the user explicitly runs `tring -v`, `tring version` or `tring update`, or when
//! `[update] check = "daily" | "weekly"` is configured and a normal command finds a stale cache.

use std::cmp::Ordering;
use std::fmt;
#[cfg(feature = "update")]
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::install;
use crate::paths;

#[cfg(feature = "update")]
const DEFAULT_API: &str = "https://api.github.com/repos/oxamila/tring/releases?per_page=30";
#[cfg(feature = "update")]
const RELEASES_PAGE: &str = "https://github.com/oxamila/tring/releases/tag/";

/// A release channel. Stable means final releases only; beta adds `-beta.N` and `-rc.N`;
/// alpha adds every prerelease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Beta,
    Alpha,
}

impl Channel {
    pub fn parse(value: &str) -> Option<Channel> {
        match value.trim().to_ascii_lowercase().as_str() {
            "stable" | "latest" => Some(Channel::Stable),
            "beta" => Some(Channel::Beta),
            "alpha" => Some(Channel::Alpha),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
            Channel::Alpha => "alpha",
        }
    }

    #[cfg_attr(not(any(feature = "update", test)), allow(dead_code))]
    pub fn allows(self, version: &Version) -> bool {
        if version.pre.is_empty() {
            return true;
        }
        match self {
            Channel::Stable => false,
            Channel::Alpha => true,
            Channel::Beta => version
                .pre
                .first()
                .map(|p| p.eq_ignore_ascii_case("beta") || p.eq_ignore_ascii_case("rc"))
                .unwrap_or(false),
        }
    }
}

/// How often normal commands may refresh the cached update result. `Off` is the default and
/// never contacts the network.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckPolicy {
    Off,
    Daily,
    Weekly,
}

#[allow(dead_code)]
impl CheckPolicy {
    pub fn parse(value: &str) -> CheckPolicy {
        match value.trim().to_ascii_lowercase().as_str() {
            "daily" => CheckPolicy::Daily,
            "weekly" => CheckPolicy::Weekly,
            _ => CheckPolicy::Off,
        }
    }

    #[cfg(feature = "update")]
    fn is_due(self) -> bool {
        let max_age = match self {
            CheckPolicy::Off => return false,
            CheckPolicy::Daily => 86_400,
            CheckPolicy::Weekly => 604_800,
        };
        match read_cache().map(|c| now_unix().saturating_sub(c.checked_at)) {
            Some(age) => age >= max_age,
            None => true,
        }
    }
}

/// Minimal SemVer value. Build metadata is ignored, as SemVer requires for precedence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(value: &str) -> Option<Version> {
        let value = value.trim();
        let value = value.strip_prefix('v').unwrap_or(value);
        let value = value.split('+').next().unwrap_or(value);
        let (core, pre) = match value.split_once('-') {
            Some((core, pre)) => {
                if pre.is_empty() {
                    return None;
                }
                (core, Some(pre))
            }
            None => (value, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let pre: Vec<String> = match pre {
            Some(pre) => pre.split('.').map(str::to_string).collect(),
            None => Vec::new(),
        };
        if pre
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }

    #[cfg(feature = "update")]
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| cmp_pre(&self.pre, &other.pre))
    }
}

fn cmp_pre(a: &[String], b: &[String]) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        // A final release has higher precedence than any prerelease.
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for (x, y) in a.iter().zip(b) {
                let ord = cmp_ident(x, y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            a.len().cmp(&b.len())
        }
    }
}

fn cmp_ident(a: &str, b: &str) -> Ordering {
    let a_numeric = is_numeric(a);
    let b_numeric = is_numeric(b);
    match (a_numeric, b_numeric) {
        (true, true) => cmp_numeric(a, b),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

fn is_numeric(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn cmp_numeric(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[cfg(feature = "update")]
#[derive(Debug, Clone)]
struct Release {
    version: Version,
    tag: String,
    url: String,
}

#[cfg(feature = "update")]
struct CheckOutcome {
    channel: Channel,
    current: Version,
    release: Release,
}

#[allow(dead_code)]
#[derive(Debug, Serialize, Deserialize)]
struct Cache {
    checked_at: u64,
    channel: String,
    current: String,
    latest: String,
    tag: String,
    url: String,
    prerelease: bool,
}

pub struct UpdateArgs {
    pub channel: Option<String>,
    pub exact: Option<String>,
    pub check: bool,
    pub json: bool,
}

fn target() -> &'static str {
    option_env!("TRING_TARGET").unwrap_or("unknown")
}

fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version is valid SemVer")
}

#[cfg(feature = "update")]
fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn cache_path() -> std::path::PathBuf {
    paths::state_dir().join("update.json")
}

fn read_cache() -> Option<Cache> {
    let text = std::fs::read_to_string(cache_path()).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(feature = "update")]
fn write_cache(outcome: &CheckOutcome) {
    let cache = Cache {
        checked_at: now_unix(),
        channel: outcome.channel.as_str().to_string(),
        current: outcome.current.to_string(),
        latest: outcome.release.version.to_string(),
        tag: outcome.release.tag.clone(),
        url: release_url(&outcome.release),
        prerelease: outcome.release.version.is_prerelease(),
    };
    let Ok(body) = serde_json::to_vec_pretty(&cache) else {
        return;
    };
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = crate::event::write_atomic(&path, &body);
}

#[cfg(feature = "update")]
fn release_url(release: &Release) -> String {
    if release.url.is_empty() {
        format!("{RELEASES_PAGE}{}", release.tag)
    } else {
        release.url.clone()
    }
}

#[cfg(feature = "update")]
fn api_url() -> String {
    std::env::var("TRING_UPDATE_API").unwrap_or_else(|_| DEFAULT_API.to_string())
}

#[cfg(feature = "update")]
fn http_get(url: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(4))
        .timeout_read(std::time::Duration::from_secs(6))
        .user_agent(concat!("tring/", env!("CARGO_PKG_VERSION")))
        .build();
    match agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(response) => response.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            let message = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| {
                    v.get("message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            Err(format!("GitHub API returned {code}: {message}"))
        }
        Err(e) => Err(format!("network error: {e}")),
    }
}

#[cfg(feature = "update")]
fn fetch_releases() -> Result<Vec<Release>, String> {
    let body = http_get(&api_url())?;
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("invalid release list: {e}"))?;
    let list = value
        .as_array()
        .ok_or_else(|| "unexpected release list from GitHub".to_string())?;
    let mut releases = Vec::new();
    for item in list {
        if item.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let tag = item
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let Some(version) = Version::parse(tag) else {
            continue;
        };
        let url = item
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        releases.push(Release {
            version,
            tag: tag.to_string(),
            url,
        });
    }
    Ok(releases)
}

#[cfg(feature = "update")]
fn select(releases: Vec<Release>, channel: Channel) -> Option<Release> {
    releases
        .into_iter()
        .filter(|r| channel.allows(&r.version))
        .max_by(|a, b| a.version.cmp(&b.version))
}

#[cfg(feature = "update")]
fn check_live(channel: Channel, exact: Option<&Version>) -> Result<CheckOutcome, String> {
    let releases = fetch_releases()?;
    let current = current_version();
    let release = match exact {
        Some(wanted) => releases
            .into_iter()
            .find(|r| r.version == *wanted)
            .ok_or_else(|| format!("version {wanted} was not found in the GitHub releases"))?,
        None => select(releases, channel)
            .ok_or_else(|| format!("no {} release was found", channel.as_str()))?,
    };
    Ok(CheckOutcome {
        channel,
        current,
        release,
    })
}

/// `tring -v` and `tring version`: detailed version, install method and live update status.
/// Never fails: a failed check is reported on one line and the command exits 0.
pub fn cmd_version() -> Result<i32, String> {
    let cfg = Config::load().unwrap_or_else(|_| Config::builtin_default());
    let channel = cfg.update.channel();
    let info = install::detect();

    println!("tring {} ({})", env!("CARGO_PKG_VERSION"), target());
    println!("install: {} ({})", info.method.label(), info.display);

    #[cfg(feature = "update")]
    {
        match check_live(channel, None) {
            Ok(outcome) => {
                write_cache(&outcome);
                if outcome.release.version > outcome.current {
                    println!(
                        "update:  {} available ({})",
                        outcome.release.version,
                        outcome.channel.as_str()
                    );
                    println!("         run `tring update` for the upgrade command");
                } else {
                    println!("update:  up to date ({})", outcome.channel.as_str());
                }
            }
            Err(e) => println!("update:  check failed ({e})"),
        }
    }
    #[cfg(not(feature = "update"))]
    {
        let _ = channel;
        println!("update:  unavailable in this build (rebuild with --features update)");
    }
    Ok(0)
}

/// `tring update`: check a channel (or an exact version) and print the manual upgrade command.
/// Nothing is downloaded or executed.
pub fn cmd_update(args: UpdateArgs) -> Result<i32, String> {
    let cfg = Config::load().unwrap_or_else(|_| Config::builtin_default());
    let channel = match args.channel.as_deref() {
        Some(value) => Channel::parse(value)
            .ok_or_else(|| format!("unknown channel `{value}` (use stable|beta|alpha|latest)"))?,
        None => cfg.update.channel(),
    };
    let exact = match args.exact.as_deref() {
        Some(value) => Some(
            Version::parse(value)
                .ok_or_else(|| format!("invalid version `{value}` (expected e.g. 0.3.0-beta.2)"))?,
        ),
        None => None,
    };
    let info = install::detect();

    #[cfg(feature = "update")]
    {
        let outcome = match check_live(channel, exact.as_ref()) {
            Ok(outcome) => outcome,
            Err(e) => {
                eprintln!("tring: update check failed: {e}");
                return Ok(1);
            }
        };
        if exact.is_none() {
            write_cache(&outcome);
        }
        if args.json {
            print_json(&outcome, &info, exact.is_some());
        } else {
            print_update(&outcome, &info, args.check, exact.is_some());
        }
        Ok(0)
    }

    #[cfg(not(feature = "update"))]
    {
        let _ = (channel, exact, args.check);
        if args.json {
            let value = serde_json::json!({
                "current": current_version().to_string(),
                "channel": channel.as_str(),
                "status": "unavailable",
                "install": info.method.label(),
                "install_path": info.display,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            );
        } else {
            println!("current: {} ({})", current_version(), target());
            println!("channel: {}", channel.as_str());
            println!("install: {} ({})", info.method.label(), info.display);
            println!("update:  unavailable in this build (rebuild with --features update)");
        }
        Ok(0)
    }
}

#[cfg(feature = "update")]
fn print_update(
    outcome: &CheckOutcome,
    info: &install::InstallInfo,
    check_only: bool,
    exact: bool,
) {
    println!("current: {} ({})", outcome.current, target());
    println!("channel: {}", outcome.channel.as_str());
    if exact {
        println!("target:  {}", outcome.release.version);
    } else {
        println!("latest:  {}", outcome.release.version);
    }
    let order = outcome.release.version.cmp(&outcome.current);
    let status = match order {
        Ordering::Greater => "update available",
        Ordering::Equal if exact => "already installed",
        Ordering::Equal => "up to date",
        Ordering::Less if exact => "older version requested",
        Ordering::Less => "up to date",
    };
    println!("status:  {status}");
    println!("install: {} ({})", info.method.label(), info.display);

    let actionable = order == Ordering::Greater || (exact && order == Ordering::Less);
    if actionable && !check_only {
        let version = outcome.release.version.to_string();
        match install::upgrade_command(info.method, &version, &install::current_features()) {
            Some(command) => println!("run:     {command}"),
            None => {
                println!("download: {}", release_url(&outcome.release));
                println!(
                    "verify:   compare against SHA256SUMS.txt, then replace the binary manually"
                );
            }
        }
    }
}

#[cfg(feature = "update")]
fn print_json(outcome: &CheckOutcome, info: &install::InstallInfo, exact: bool) {
    let order = outcome.release.version.cmp(&outcome.current);
    let actionable = order == Ordering::Greater || (exact && order == Ordering::Less);
    let command = if actionable {
        install::upgrade_command(
            info.method,
            &outcome.release.version.to_string(),
            &install::current_features(),
        )
    } else {
        None
    };
    let status = match order {
        Ordering::Greater => "update-available",
        Ordering::Equal if exact => "already-installed",
        Ordering::Equal => "up-to-date",
        Ordering::Less if exact => "older-requested",
        Ordering::Less => "up-to-date",
    };
    let value = serde_json::json!({
        "current": outcome.current.to_string(),
        "target": outcome.release.version.to_string(),
        "channel": outcome.channel.as_str(),
        "status": status,
        "install": info.method.label(),
        "install_path": info.display,
        "command": command,
        "url": release_url(&outcome.release),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&value).unwrap_or_default()
    );
}

/// Called after interactive commands. Refreshes the cache only when the user opted into
/// `check = "daily" | "weekly"`, then prints a one-line notice from the cached result.
pub fn after_command() {
    let cfg = Config::load().unwrap_or_else(|_| Config::builtin_default());
    let channel = cfg.update.channel();

    #[cfg(feature = "update")]
    if cfg.update.check_policy().is_due() {
        if let Ok(outcome) = check_live(channel, None) {
            write_cache(&outcome);
        }
    }

    print_cached_notice(channel);
}

fn print_cached_notice(channel: Channel) {
    let Some(cache) = read_cache() else {
        return;
    };
    if cache.channel != channel.as_str() {
        return;
    }
    let Some(latest) = Version::parse(&cache.latest) else {
        return;
    };
    let current = current_version();
    if latest > current {
        eprintln!(
            "tring: update {latest} available ({}). Run `tring update` for the command.",
            channel.as_str()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(value: &str) -> Version {
        Version::parse(value).unwrap_or_else(|| panic!("{value} should parse"))
    }

    #[test]
    fn parses_versions() {
        assert_eq!(v("0.2.2").to_string(), "0.2.2");
        assert_eq!(v("v0.3.0").to_string(), "0.3.0");
        assert_eq!(v(" 0.3.0 ").to_string(), "0.3.0");
        assert_eq!(v("0.3.0-beta.2").to_string(), "0.3.0-beta.2");
        assert_eq!(v("0.3.0-rc.1+build.7").to_string(), "0.3.0-rc.1");
        assert_eq!(v("0.3.0+meta"), v("0.3.0"));
        assert!(Version::parse("0.3").is_none());
        assert!(Version::parse("0.3.0.1").is_none());
        assert!(Version::parse("0.3.x").is_none());
        assert!(Version::parse("0.3.0-").is_none());
        assert!(Version::parse("0.3.0-beta..1").is_none());
        assert!(Version::parse("0.3.0-beta_1").is_none());
        assert!(Version::parse("not-a-version").is_none());
    }

    #[test]
    fn orders_versions_like_semver() {
        let ordered = [
            "0.2.2",
            "0.3.0-alpha.1",
            "0.3.0-alpha.2",
            "0.3.0-alpha.beta",
            "0.3.0-beta.1",
            "0.3.0-beta.2",
            "0.3.0-beta.11",
            "0.3.0-rc.1",
            "0.3.0",
            "0.3.1",
        ];
        for pair in ordered.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-alpha.1") < v("1.0.0-alpha.beta"));
        assert!(v("1.0.0-beta.11") > v("1.0.0-beta.2"));
        assert_eq!(v("0.3.0"), v("0.3.0"));
        assert_eq!(v("0.3.0+abc"), v("0.3.0+xyz"));
    }

    #[test]
    fn channels_filter_prereleases() {
        assert!(Channel::Stable.allows(&v("0.3.0")));
        assert!(!Channel::Stable.allows(&v("0.3.0-beta.1")));
        assert!(Channel::Beta.allows(&v("0.3.0-beta.1")));
        assert!(Channel::Beta.allows(&v("0.3.0-rc.1")));
        assert!(Channel::Beta.allows(&v("0.3.0-BETA.1")));
        assert!(!Channel::Beta.allows(&v("0.3.0-alpha.1")));
        assert!(Channel::Alpha.allows(&v("0.3.0-alpha.1")));
        assert!(Channel::Alpha.allows(&v("0.3.0-beta.1")));
        assert_eq!(Channel::Stable.as_str(), "stable");
        assert_eq!(Channel::Beta.as_str(), "beta");
        assert_eq!(Channel::Alpha.as_str(), "alpha");
    }

    #[cfg(feature = "update")]
    #[test]
    fn selects_highest_allowed_release() {
        let releases = vec![
            Release {
                version: v("0.3.0"),
                tag: "v0.3.0".into(),
                url: String::new(),
            },
            Release {
                version: v("0.4.0-beta.1"),
                tag: "v0.4.0-beta.1".into(),
                url: String::new(),
            },
        ];
        let stable = select(releases.clone(), Channel::Stable).unwrap();
        assert_eq!(stable.version, v("0.3.0"));
        let beta = select(releases.clone(), Channel::Beta).unwrap();
        assert_eq!(beta.version, v("0.4.0-beta.1"));
        let alpha = select(releases, Channel::Alpha).unwrap();
        assert_eq!(alpha.version, v("0.4.0-beta.1"));

        let only_pre = vec![Release {
            version: v("0.4.0-alpha.1"),
            tag: "v0.4.0-alpha.1".into(),
            url: String::new(),
        }];
        assert!(select(only_pre, Channel::Stable).is_none());
    }

    #[test]
    fn parses_channels_and_policies() {
        assert_eq!(Channel::parse("latest"), Some(Channel::Stable));
        assert_eq!(Channel::parse(" STABLE "), Some(Channel::Stable));
        assert_eq!(Channel::parse("BETA"), Some(Channel::Beta));
        assert_eq!(Channel::parse("Alpha"), Some(Channel::Alpha));
        assert_eq!(Channel::parse("nope"), None);
        assert_eq!(CheckPolicy::parse("daily"), CheckPolicy::Daily);
        assert_eq!(CheckPolicy::parse(" Weekly "), CheckPolicy::Weekly);
        assert_eq!(CheckPolicy::parse("sometimes"), CheckPolicy::Off);
        assert_eq!(CheckPolicy::parse("off"), CheckPolicy::Off);
    }

    #[test]
    fn cache_json_round_trips() {
        let cache = Cache {
            checked_at: 42,
            channel: "beta".into(),
            current: "0.2.2".into(),
            latest: "0.3.0-beta.1".into(),
            tag: "v0.3.0-beta.1".into(),
            url: "https://example.invalid/release".into(),
            prerelease: true,
        };
        let text = serde_json::to_string(&cache).unwrap();
        let back: Cache = serde_json::from_str(&text).unwrap();
        assert_eq!(back.checked_at, 42);
        assert_eq!(back.channel, "beta");
        assert_eq!(back.latest, "0.3.0-beta.1");
        assert!(back.prerelease);
        assert_eq!(back.url, "https://example.invalid/release");
    }
}
