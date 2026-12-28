//! Ad and tracker blocking with Brave's `adblock` engine.
//!
//! Filter lists are downloaded once and refreshed every few days. The compiled
//! engine is cached so later starts do not parse the lists again.

use adblock::{
    Engine,
    lists::{FilterSet, ParseOptions},
    request::Request,
    resources::{PermissionMask, Resource},
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    fs, io,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    time::Duration,
};

const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 60 * 60);
/// uBlock Origin's scriptlets and stand-in files, exported to JSON by Ghostery.
const RESOURCES_URL: &str =
    "https://raw.githubusercontent.com/ghostery/adblocker/master/packages/adblocker/assets/ublock-origin/resources.json";
/// Rules that call privileged scriptlets need this permission, and so do the scriptlets.
const TRUSTED: u8 = 1;

/// Name, URL, and whether the list may use uBlock's privileged scriptlets.
const LISTS: [(&str, &str, bool); 8] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt", false),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt", false),
    ("ubo-filters.txt", "https://ublockorigin.github.io/uAssets/filters/filters.min.txt", true),
    ("ubo-privacy.txt", "https://ublockorigin.github.io/uAssets/filters/privacy.min.txt", true),
    ("ubo-badware.txt", "https://ublockorigin.github.io/uAssets/filters/badware.min.txt", true),
    (
        "peter-lowe.txt",
        "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=1&mimetype=plaintext",
        false,
    ),
    ("ubo-quick-fixes.txt", "https://ublockorigin.github.io/uAssets/filters/quick-fixes.min.txt", true),
    ("ubo-unbreak.txt", "https://ublockorigin.github.io/uAssets/filters/unbreak.min.txt", true),
];

pub enum Verdict {
    Allow,
    Block,
    /// Answer with a harmless stand-in so the page does not break.
    Replace { mime: String, body: Vec<u8> },
}

/// Per-page hiding rules and scripts.
#[derive(Default)]
pub struct Cosmetics {
    pub css: String,
    pub script: String,
    pub generic: bool,
    pub exceptions: HashSet<String>,
}

#[derive(Default)]
pub struct Shields {
    engine: RefCell<Option<Engine>>,
    off: RefCell<HashSet<String>>,
    pub total: Cell<u64>,
}

impl Shields {
    pub fn new(off: HashSet<String>, total: u64) -> Self {
        Self { engine: RefCell::new(None), off: RefCell::new(off), total: Cell::new(total) }
    }

    pub fn install(&self, engine: Engine) {
        *self.engine.borrow_mut() = Some(engine);
    }

    pub fn is_ready(&self) -> bool {
        self.engine.borrow().is_some()
    }

    pub fn enabled_for(&self, host: &str) -> bool {
        !self.off.borrow().contains(host)
    }

    /// Returns the updated set of hosts with shields off.
    pub fn toggle(&self, host: &str) -> HashSet<String> {
        let mut off = self.off.borrow_mut();
        if !off.remove(host) {
            off.insert(host.to_string());
        }
        off.clone()
    }

    pub fn check(&self, url: &str, page: &str, kind: &str) -> Verdict {
        let engine = self.engine.borrow();
        let Some(engine) = engine.as_ref() else { return Verdict::Allow };
        let Ok(request) = Request::new(url, page, kind, "") else { return Verdict::Allow };
        let result = engine.check_network_request(&request);
        if !result.should_block() {
            return Verdict::Allow;
        }
        self.total.set(self.total.get() + 1);
        result.redirect.as_deref().and_then(decode_data_url).unwrap_or(Verdict::Block)
    }

    pub fn cosmetics(&self, url: &str) -> Cosmetics {
        let engine = self.engine.borrow();
        let Some(engine) = engine.as_ref() else { return Cosmetics::default() };
        let found = engine.url_cosmetic_resources(url);
        Cosmetics {
            css: hide_rules(&found.hide_selectors),
            script: found.injected_script,
            generic: !found.generichide,
            exceptions: found.exceptions,
        }
    }

    /// Hiding rules for the classes and ids that occur on a page.
    pub fn generic_css(&self, classes: &[String], ids: &[String], exceptions: &HashSet<String>) -> String {
        let engine = self.engine.borrow();
        engine.as_ref().map_or_else(String::new, |engine| {
            hide_rules(&engine.hidden_class_id_selectors(classes, ids, exceptions))
        })
    }
}

/// One rule per selector: a selector the browser rejects only loses itself.
fn hide_rules<'a>(selectors: impl IntoIterator<Item = &'a String>) -> String {
    selectors.into_iter().map(|selector| format!("{selector}{{display:none!important}}\n")).collect()
}

fn decode_data_url(url: &str) -> Option<Verdict> {
    let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    Some(Verdict::Replace { mime: mime.to_string(), body: BASE64_STANDARD.decode(data).ok()? })
}

/// Runs on its own thread; calls `ready` with the cached engine and again after an update.
/// Without `refresh`, lists are only downloaded when there are none yet.
pub fn load(dir: &Path, refresh: bool, ready: impl Fn(Engine)) {
    // The number changes with LISTS, so that an update of the browser fetches new lists at once.
    let cache = dir.join("engine-2.dat");
    let _ = fs::remove_file(dir.join("engine.dat"));
    let cached = fs::read(&cache).ok().and_then(|bytes| {
        let mut engine = Engine::new_with_filter_set(FilterSet::new(false));
        engine.deserialize(&bytes).ok()?;
        engine.use_resources(read_resources(dir));
        Some(engine)
    });
    let fresh = cached.is_some()
        && (!refresh
            || fs::metadata(&cache)
                .and_then(|meta| meta.modified())
                .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < MAX_AGE)));
    if let Some(engine) = cached {
        ready(engine);
    }
    if fresh {
        return;
    }
    match update(dir) {
        Ok(engine) => {
            if let Err(error) = fs::write(&cache, engine.serialize()) {
                eprintln!("cannot cache the filter engine: {error}");
            }
            ready(engine);
        }
        Err(error) => eprintln!("cannot update the filter lists: {error}"),
    }
}

fn update(dir: &Path) -> io::Result<Engine> {
    fs::create_dir_all(dir)?;
    let mut filters = FilterSet::new(false);
    let mut loaded = 0;
    for (name, url, trusted) in LISTS {
        let path = dir.join(name);
        if let Err(error) = download(url, &path) {
            eprintln!("{name}: {error}");
        }
        // A failed download falls back to the previous copy.
        if let Ok(text) = fs::read_to_string(&path) {
            let permissions = if trusted { PermissionMask::from_bits(TRUSTED) } else { PermissionMask::default() };
            filters.add_filter_list(text, ParseOptions { permissions, ..ParseOptions::default() });
            loaded += 1;
        }
    }
    if loaded == 0 {
        return Err(io::Error::other("no filter list is available"));
    }
    if let Err(error) = download(RESOURCES_URL, &dir.join("resources.json")) {
        eprintln!("resources.json: {error}");
    }
    let mut engine = Engine::new_with_filter_set(filters);
    engine.use_resources(read_resources(dir));
    Ok(engine)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Export {
    scriptlets: Vec<Exported>,
    redirects: Vec<Exported>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Exported {
    name: String,
    aliases: Vec<String>,
    body: String,
    dependencies: Vec<String>,
    requires_trust: bool,
    content_type: String,
}

fn read_resources(dir: &Path) -> Vec<Resource> {
    match fs::read(dir.join("resources.json")).map(|bytes| parse_resources(&bytes)) {
        Ok(Ok(resources)) => resources,
        Ok(Err(error)) => {
            eprintln!("resources.json: {error}");
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

fn parse_resources(json: &[u8]) -> serde_json::Result<Vec<Resource>> {
    let export: Export = serde_json::from_slice(json)?;
    let scriptlets = export.scriptlets.into_iter().map(|item| {
        // Names ending in ".fn" are helpers that other scriptlets depend on.
        let mime = if item.name.ends_with(".fn") { "fn/javascript" } else { "application/javascript" };
        (mime.to_string(), BASE64_STANDARD.encode(&item.body), item)
    });
    let redirects = export.redirects.into_iter().map(|item| {
        let mime = item.content_type.split(';').next().unwrap_or_default().to_string();
        let content = if item.content_type.contains(";base64") {
            item.body.clone()
        } else {
            BASE64_STANDARD.encode(&item.body)
        };
        (mime, content, item)
    });
    scriptlets
        .chain(redirects)
        .map(|(mime, content, item)| {
            serde_json::from_value(serde_json::json!({
                "name": item.name,
                "aliases": item.aliases,
                "kind": { "mime": mime },
                "content": content,
                "dependencies": item.dependencies,
                "permission": if item.requires_trust { TRUSTED } else { 0 },
            }))
        })
        .collect()
}

/// curl ships with Windows, which saves linking an HTTP and TLS stack for a few files.
pub fn curl(protocols: &str) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut command = Command::new(Path::new(&system).join("System32").join("curl.exe"));
    command
        .args(["--silent", "--fail", "--location", "--proto", protocols, "--proto-redir", "=https"])
        .creation_flags(CREATE_NO_WINDOW);
    command
}

fn download(url: &str, path: &Path) -> io::Result<()> {
    let temporary = path.with_extension("part");
    let status = curl("=https").args(["--max-time", "120", "--output"]).arg(&temporary).arg(url).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("curl failed with {status}")));
    }
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shields(rules: &str) -> Shields {
        let mut filters = FilterSet::new(false);
        filters.add_filter_list(rules.to_string(), ParseOptions::default());
        let shields = Shields::default();
        shields.install(Engine::new_with_filter_set(filters));
        shields
    }

    #[test]
    fn blocks_listed_requests_only() {
        let shields = shields("||ads.example^$third-party");
        let page = "https://news.example.org/";
        assert!(matches!(shields.check("https://ads.example/a.js", page, "script"), Verdict::Block));
        assert!(matches!(shields.check("https://cdn.example/a.js", page, "script"), Verdict::Allow));
        assert_eq!(shields.total.get(), 1);
    }

    #[test]
    fn hides_elements() {
        let shields = shields("###banner\nsite.example##.promo");
        let page = shields.cosmetics("https://site.example/");
        assert!(page.css.contains(".promo{display:none!important}"));
        let css = shields.generic_css(&[], &["banner".to_string()], &page.exceptions);
        assert!(css.contains("#banner{display:none!important}"));
    }

    #[test]
    fn scriptlets_respect_trust() {
        let json = br#"{"scriptlets":[
            {"name":"helper.fn","aliases":[],"body":"function helper(){}","dependencies":[]},
            {"name":"set-constant.js","aliases":["set.js"],"body":"function setConstant(){helper()}","dependencies":["helper.fn"]},
            {"name":"trusted-x.js","aliases":[],"body":"function trustedX(){}","dependencies":[],"requiresTrust":true}
        ],"redirects":[{"name":"noop.js","aliases":[],"body":"(()=>{})()","contentType":"application/javascript"}]}"#;
        let rules = "site.example##+js(set, a, 1)\nsite.example##+js(trusted-x, a)\n||ads.example^$script,redirect=noop.js";
        let script = |permissions| {
            let mut filters = FilterSet::new(false);
            filters.add_filter_list(rules.to_string(), ParseOptions { permissions, ..ParseOptions::default() });
            let mut engine = Engine::new_with_filter_set(filters);
            engine.use_resources(parse_resources(json).unwrap());
            let shields = Shields::default();
            shields.install(engine);
            let verdict = shields.check("https://ads.example/a.js", "https://site.example/", "script");
            assert!(matches!(verdict, Verdict::Replace { body, .. } if body == b"(()=>{})()"));
            shields.cosmetics("https://site.example/").script
        };
        let plain = script(PermissionMask::default());
        assert!(plain.contains("function setConstant") && plain.contains("function helper"));
        assert!(!plain.contains("trustedX"));
        assert!(script(PermissionMask::from_bits(TRUSTED)).contains("trustedX"));
    }

    #[test]
    fn sites_can_be_excluded() {
        let shields = Shields::default();
        assert!(shields.enabled_for("a.com"));
        assert!(shields.toggle("a.com").contains("a.com"));
        assert!(!shields.enabled_for("a.com"));
        assert!(shields.toggle("a.com").is_empty());
    }
}
