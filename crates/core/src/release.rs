//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Only the OLED fork can supply installable releases, including with an existing config.
pub const REPO: &str = "ksemaj/smooth";
/// The file of a release that is the program, for this processor. Older copies know the first name only.
const FILE: &str = if cfg!(target_arch = "aarch64") { "smooth-arm64.exe" } else { "smooth.exe" };
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The original Smooth is news only. Ignore all assets and links, and accept the same
/// stable tag format as the fork's upstream workflow.
pub fn upstream_version(json: &str) -> Option<Version> {
    #[derive(Deserialize)]
    struct Tag {
        tag_name: String,
        draft: bool,
        prerelease: bool,
    }
    let tag: Tag = serde_json::from_str(json).ok()?;
    if tag.draft || tag.prerelease {
        return None;
    }
    let version = Version::parse(&tag.tag_name)?;
    (tag.tag_name == format!("v{version}")).then_some(version)
}

/// Kept in `upstream.json`, separately from the OLED installer's own notifications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Upstream {
    /// Unix seconds of the last successful check.
    pub checked: i64,
    pub latest: Option<Version>,
    pub told: Option<Version>,
}
impl Upstream {
    /// Check immediately on first run or if the clock went back.
    pub fn due_in_ms(&self, now: i64) -> u64 {
        if self.latest.is_none() || self.checked <= 0 || self.checked > now {
            return 0;
        }
        (86_400 - (now - self.checked)).max(0) as u64 * 1000
    }
    pub fn record(&mut self, now: i64, version: Version) {
        self.checked = now;
        self.latest = Some(version);
    }
    pub fn newer(&self) -> Option<Version> {
        self.latest.filter(|v| *v > Version::own())
    }
    /// Call only when a notification can be shown, so a quiet check can still be announced later.
    pub fn tell(&mut self) -> Option<Version> {
        let v = self.newer().filter(|v| self.told.is_none_or(|t| t < *v))?;
        self.told = Some(v);
        Some(v)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched.
    pub url: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool).unwrap_or(false)) {
        return None;
    }
    let file = v.get("assets")?.as_array()?.iter().find(|a| text(a, "name") == FILE)?;
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        version: Version::parse(&text(&v, "tag_name"))?,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        page: text(&v, "html_url"),
    };
    let ours = r.url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) && r.page.starts_with(&format!("https://github.com/{REPO}/releases/"));
    let whole = r.sum.len() == 64 && r.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size);
    (ours && whole).then_some(r)
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some(b) = rest[a + 1..].find("](").map(|b| a + 1 + b) else { break };
        if let Some(inner) = rest[a + 1..b].rfind('[') {
            out += &rest[..a + 1 + inner];
            rest = &rest[a + 1 + inner..];
            continue;
        }
        let Some(c) = rest[b + 2..].find(')').map(|c| b + 2 + c) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => Some(News::Failed(f)),
            _ => was.filter(|w| *w < own).map(|_| News::Updated),
        }
    }
    /// Whether this version is still news. It is only once.
    pub fn tell(&mut self, v: Version) -> bool {
        let new = Version::parse(&self.told).is_none_or(|t| t < v);
        if new {
            self.told = v.to_string();
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/ksemaj/smooth/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": FILE, "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/ksemaj/smooth/releases/assets/1",
                "browser_download_url": "https://github.com/ksemaj/smooth/releases/download/v0.3.0/smooth.exe",
            }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    /// The program for the other kind of processor.
    const OTHER: &str = if cfg!(target_arch = "aarch64") { "smooth.exe" } else { "smooth-arm64.exe" };

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    #[test]
    fn each_processor_gets_its_own_file() {
        let r = answer(|v| {
            let mut other = v["assets"][0].clone();
            (other["name"], other["size"]) = (OTHER.into(), 1.into());
            v["assets"].as_array_mut().unwrap().insert(0, other);
        });
        assert_eq!(r.unwrap().size, 3_000_000);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = OTHER.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/ksemaj/smooth-shell/releases/download/v0.3.0/smooth.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/ksemaj/smooth/releases/download/v0.3.0/smooth.exe".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    #[test]
    fn oled_rejects_upstream_binaries_and_release_pages() {
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/fursonek/smooth/releases/download/v0.3.0/smooth.exe".into()), None);
        assert_eq!(answer(|v| v["html_url"] = "https://github.com/fursonek/smooth/releases/tag/v0.3.0".into()), None);
    }
    #[test]
    fn upstream_needs_only_a_stable_tag() {
        let mut reply = serde_json::json!({"tag_name":"v1.2.3","draft":false,"prerelease":false});
        assert_eq!(upstream_version(&reply.to_string()), Some(Version(1, 2, 3)));
        reply["assets"] = serde_json::json!([{"browser_download_url":"https://example.com/smooth.exe"}]);
        assert_eq!(upstream_version(&reply.to_string()), Some(Version(1, 2, 3)));
        for flag in ["draft", "prerelease"] {
            reply[flag] = true.into();
            assert_eq!(upstream_version(&reply.to_string()), None);
            reply[flag] = false.into();
        }
        for tag in ["v1.2.3-beta", "v1.2", "vv1.2.3", "1.2.3", " v1.2.3"] {
            reply["tag_name"] = tag.into();
            assert_eq!(upstream_version(&reply.to_string()), None);
        }
        assert_eq!(upstream_version(r#"{"tag_name":"v1.2.3"}"#), None);
        assert_eq!(upstream_version("not JSON"), None);
    }
    #[test]
    fn upstream_checks_daily_across_restarts() {
        let now = 1_700_000_000;
        let mut u = Upstream::default();
        assert_eq!(u.due_in_ms(now), 0);
        u.record(now, Version::own());
        let u: Upstream = serde_json::from_str(&serde_json::to_string(&u).unwrap()).unwrap();
        assert_eq!(u.due_in_ms(now), 86_400_000);
        assert_eq!(u.due_in_ms(now + 86_399), 1000);
        assert_eq!(u.due_in_ms(now + 86_400), 0);
        assert_eq!(u.due_in_ms(now + 100_000), 0);
        assert_eq!(u.due_in_ms(now - 1), 0);
    }
    #[test]
    fn upstream_announces_only_newer_versions_once() {
        let own = Version::own();
        let next = Version(own.0, own.1, own.2 + 1);
        let mut u = Upstream::default();
        for v in [Version::default(), own] {
            u.record(1, v);
            assert_eq!(u.tell(), None);
        }
        u.record(2, next);
        assert_eq!(u.newer(), Some(next));
        assert_eq!(u.tell(), Some(next));
        let mut u: Upstream = serde_json::from_str(&serde_json::to_string(&u).unwrap()).unwrap();
        u.record(3, next);
        assert_eq!(u.newer(), Some(next));
        assert_eq!(u.tell(), None);
        let later = Version(own.0, own.1 + 1, 0);
        u.record(4, later);
        assert_eq!(u.tell(), Some(later));
        u.record(5, next);
        assert_eq!(u.tell(), None);
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 2, 9)) && m.tell(Version(0, 3, 1)));
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(Version(0, 2, 0)), None);
    }
    #[test]
    fn bracketed_text_before_a_link_is_kept() {
        assert_eq!(plain("[fix] see [notes](https://example.com)"), "[fix] see notes");
        assert_eq!(plain("[unclosed [link](https://example.com)"), "[unclosed link");
        assert_eq!(plain("[](https://example.com)"), "");
    }
}
