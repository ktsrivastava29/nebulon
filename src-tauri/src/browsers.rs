//! Which browser (and which Chrome/Edge/Brave profile) opens links from the
//! terminals. Everything is local: installed browsers are found on disk and
//! profile names are read from each Chromium-family browser's own
//! `Local State` file. Links are opened by starting the browser directly with
//! the URL as an argument, never through a shell.

use crate::model::LinkBrowser;
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// Folder name passed as `--profile-directory` ("Default", "Profile 1").
    pub dir: String,
    /// What the user calls it, with the signed-in email when known.
    pub name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Browser {
    pub id: String,
    pub name: String,
    pub profiles: Vec<Profile>,
}

struct Found {
    id: &'static str,
    name: &'static str,
    /// The .app bundle (macOS) or the executable.
    program: PathBuf,
    /// Chromium user-data folder holding `Local State`, if profiles apply.
    user_data: Option<PathBuf>,
}

/// A profile folder name we are willing to pass on a command line.
pub fn valid_profile_dir(d: &str) -> bool {
    !d.is_empty() && d.len() <= 64 && !d.starts_with('-') && d.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
}

/// Profiles listed in a Chromium `Local State` file, "Default" first.
pub fn parse_profiles(local_state: &str) -> Vec<Profile> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(local_state) else { return vec![] };
    let Some(cache) = v.pointer("/profile/info_cache").and_then(|c| c.as_object()) else { return vec![] };
    let mut out: Vec<Profile> = cache
        .iter()
        .filter(|(dir, _)| valid_profile_dir(dir))
        .map(|(dir, info)| {
            let name = info.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or(dir);
            let email = info.get("user_name").and_then(|n| n.as_str()).filter(|n| !n.is_empty());
            Profile { dir: dir.clone(), name: match email { Some(e) if e != name => format!("{name} ({e})"), _ => name.to_string() } }
        })
        .collect();
    out.sort_by_key(|p| (p.dir != "Default", p.dir.len(), p.dir.clone()));
    out
}

fn profiles_of(user_data: &Path) -> Vec<Profile> {
    std::fs::read_to_string(user_data.join("Local State")).map(|s| parse_profiles(&s)).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn installed() -> Vec<Found> {
    let home = dirs::home_dir().unwrap_or_default();
    let support = home.join("Library/Application Support");
    let app = |bundle: &str| -> Option<PathBuf> {
        [PathBuf::from("/Applications"), home.join("Applications"), PathBuf::from("/System/Volumes/Preboot/Cryptexes/App/System/Applications")]
            .iter()
            .map(|d| d.join(bundle))
            .find(|p| p.exists())
    };
    let table: [(&str, &str, &str, Option<&str>); 9] = [
        ("chrome", "Google Chrome", "Google Chrome.app", Some("Google/Chrome")),
        ("safari", "Safari", "Safari.app", None),
        ("firefox", "Firefox", "Firefox.app", None),
        ("edge", "Microsoft Edge", "Microsoft Edge.app", Some("Microsoft Edge")),
        ("brave", "Brave", "Brave Browser.app", Some("BraveSoftware/Brave-Browser")),
        ("arc", "Arc", "Arc.app", None),
        ("chromium", "Chromium", "Chromium.app", Some("Chromium")),
        ("vivaldi", "Vivaldi", "Vivaldi.app", Some("Vivaldi")),
        ("opera", "Opera", "Opera.app", None),
    ];
    table
        .iter()
        .filter_map(|(id, name, bundle, data)| Some(Found { id, name, program: app(bundle)?, user_data: data.map(|d| support.join(d)) }))
        .collect()
}

#[cfg(windows)]
fn installed() -> Vec<Found> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let local = env("LOCALAPPDATA").unwrap_or_default();
    let roots: Vec<PathBuf> = [env("ProgramFiles"), env("ProgramFiles(x86)"), Some(local.clone())].into_iter().flatten().collect();
    let find = |rel: &str| roots.iter().map(|r| r.join(rel)).find(|p| p.is_file());
    let table: [(&str, &str, &str, Option<&str>); 6] = [
        ("chrome", "Google Chrome", r"Google\Chrome\Application\chrome.exe", Some(r"Google\Chrome\User Data")),
        ("edge", "Microsoft Edge", r"Microsoft\Edge\Application\msedge.exe", Some(r"Microsoft\Edge\User Data")),
        ("firefox", "Firefox", r"Mozilla Firefox\firefox.exe", None),
        ("brave", "Brave", r"BraveSoftware\Brave-Browser\Application\brave.exe", Some(r"BraveSoftware\Brave-Browser\User Data")),
        ("vivaldi", "Vivaldi", r"Vivaldi\Application\vivaldi.exe", Some(r"Vivaldi\User Data")),
        ("chromium", "Chromium", r"Chromium\Application\chrome.exe", Some(r"Chromium\User Data")),
    ];
    table
        .iter()
        .filter_map(|(id, name, rel, data)| Some(Found { id, name, program: find(rel)?, user_data: data.map(|d| local.join(d)) }))
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn installed() -> Vec<Found> {
    let config = dirs::config_dir().unwrap_or_default();
    let table: [(&str, &str, &[&str], Option<&str>); 6] = [
        ("chrome", "Google Chrome", &["google-chrome", "google-chrome-stable"], Some("google-chrome")),
        ("firefox", "Firefox", &["firefox"], None),
        ("chromium", "Chromium", &["chromium", "chromium-browser"], Some("chromium")),
        ("edge", "Microsoft Edge", &["microsoft-edge", "microsoft-edge-stable"], Some("microsoft-edge")),
        ("brave", "Brave", &["brave-browser", "brave"], Some("BraveSoftware/Brave-Browser")),
        ("vivaldi", "Vivaldi", &["vivaldi", "vivaldi-stable"], Some("vivaldi")),
    ];
    table
        .iter()
        .filter_map(|(id, name, bins, data)| {
            let program = bins.iter().find_map(|b| which::which(b).ok())?;
            Some(Found { id, name, program, user_data: data.map(|d| config.join(d)) })
        })
        .collect()
}

/// Installed browsers with their profiles (only Chromium-family browsers have them).
pub fn list() -> Vec<Browser> {
    installed()
        .into_iter()
        .map(|f| Browser { id: f.id.into(), name: f.name.into(), profiles: f.user_data.as_deref().map(profiles_of).unwrap_or_default() })
        .collect()
}

/// Open `url` (already checked to be http/https) with the chosen browser.
/// `None` or "system" uses the system default.
pub fn open(url: &str, choice: Option<&LinkBrowser>) -> Result<()> {
    let Some(choice) = choice.filter(|c| c.browser != "system") else {
        return crate::platform::open_url(url);
    };
    if !crate::platform::is_web_url(url) {
        bail!("only http and https links can be opened");
    }
    let found = installed()
        .into_iter()
        .find(|f| f.id == choice.browser)
        .ok_or_else(|| anyhow!("The browser chosen for links ({}) wasn't found. Pick another in Settings → General.", choice.browser))?;
    let profile = choice.profile.as_deref().filter(|p| valid_profile_dir(p) && found.user_data.is_some());

    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        match profile {
            // A profile needs arguments, which `open` only passes to a new launch request;
            // Chrome hands it to the running instance.
            Some(p) => c.arg("-n").arg("-a").arg(&found.program).arg("--args").arg(format!("--profile-directory={p}")).arg(url),
            None => c.arg("-a").arg(&found.program).arg(url),
        };
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let mut c = Command::new(&found.program);
        if let Some(p) = profile {
            c.arg(format!("--profile-directory={p}"));
        }
        c.arg(url);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000 | 0x0000_0200); // no console, own process group
        }
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_from_local_state() {
        let s = r#"{"profile":{"info_cache":{
            "Profile 2":{"name":"Work","user_name":"me@work.com"},
            "Default":{"name":"Person 1","user_name":""},
            "Profile 10":{"name":"Side"},
            "--evil":{"name":"x"}
        }}}"#;
        let p = parse_profiles(s);
        let dirs: Vec<_> = p.iter().map(|p| p.dir.as_str()).collect();
        assert_eq!(dirs, ["Default", "Profile 2", "Profile 10"]);
        assert_eq!(p[1].name, "Work (me@work.com)");
        assert_eq!(p[0].name, "Person 1");
        assert!(parse_profiles("not json").is_empty());
    }

    #[test]
    fn profile_dir_guard() {
        assert!(valid_profile_dir("Profile 1") && valid_profile_dir("Default"));
        assert!(!valid_profile_dir("--headless") && !valid_profile_dir("a\"b") && !valid_profile_dir(""));
    }

    #[test]
    fn rejects_non_web_urls_with_a_browser() {
        let c = LinkBrowser { browser: "chrome".into(), profile: None };
        assert!(open("file:///etc/passwd", Some(&c)).is_err());
    }
}
