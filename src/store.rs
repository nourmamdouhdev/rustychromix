//! History, bookmarks and settings, kept as JSON files in the data directory.

use crate::nav;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_HISTORY: usize = 5000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub icon: String,
    pub visits: u32,
    /// Seconds since the Unix epoch.
    pub last: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub icon: String,
}

/// The open tabs, so they can be brought back on the next start.
#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub active: usize,
    pub tabs: Vec<SavedTab>,
}

#[derive(PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Bring back the tabs of the last session on start.
    pub restore_tabs: bool,
    pub show_bookmarks_bar: bool,
    /// Background tabs are frozen after this many minutes.
    pub suspend_after_minutes: f64,
    /// Background tabs are removed from memory after this many minutes.
    pub unload_after_minutes: f64,
    /// Hosts where ads and trackers are allowed.
    pub shields_off: HashSet<String>,
    pub total_blocked: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            restore_tabs: true,
            show_bookmarks_bar: true,
            suspend_after_minutes: 5.0,
            unload_after_minutes: 30.0,
            shields_off: HashSet::new(),
            total_blocked: 0,
        }
    }
}

pub struct Store {
    dir: PathBuf,
    pub history: Vec<Visit>,
    pub bookmarks: Vec<Bookmark>,
    pub settings: Settings,
    /// Incognito: only bookmarks are ever written to disk.
    pub private: bool,
    /// What session.json holds, once this run has written it.
    session: Option<Session>,
    dirty: bool,
}

impl Store {
    pub fn load(dir: &Path, private: bool) -> Self {
        Self {
            history: read(&dir.join("history.json")).unwrap_or_default(),
            bookmarks: read(&dir.join("bookmarks.json")).unwrap_or_default(),
            settings: read(&dir.join("settings.json")).unwrap_or_default(),
            dir: dir.to_path_buf(),
            private,
            session: None,
            dirty: false,
        }
    }

    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn save(&mut self) {
        if !self.dirty || self.private {
            return;
        }
        let saved = write(&self.dir.join("history.json"), &self.history)
            .and_then(|()| write(&self.dir.join("settings.json"), &self.settings));
        match saved {
            Ok(()) => self.dirty = false,
            Err(error) => eprintln!("cannot save browser data: {error}"),
        }
    }

    pub fn last_session(&self) -> Session {
        read(&self.dir.join("session.json")).unwrap_or_default()
    }

    pub fn save_session(&mut self, session: Session) {
        if self.private || self.session.as_ref() == Some(&session) {
            return;
        }
        match write(&self.dir.join("session.json"), &session) {
            Ok(()) => self.session = Some(session),
            Err(error) => eprintln!("cannot save the open tabs: {error}"),
        }
    }

    /// Picks up bookmarks changed by the other (normal or incognito) window.
    pub fn reload_bookmarks(&mut self) {
        if let Some(bookmarks) = read(&self.dir.join("bookmarks.json")) {
            self.bookmarks = bookmarks;
        }
    }

    pub fn visit(&mut self, url: &str, title: &str, icon: &str) {
        if self.private {
            return;
        }
        let last = now();
        match self.history.iter_mut().find(|visit| visit.url == url) {
            Some(visit) => {
                visit.visits += 1;
                visit.last = last;
            }
            None => {
                self.history.push(Visit {
                    url: url.to_string(),
                    title: String::new(),
                    icon: String::new(),
                    visits: 1,
                    last,
                });
                if self.history.len() > MAX_HISTORY {
                    self.history.sort_by_key(|visit| std::cmp::Reverse(visit.last));
                    self.history.truncate(MAX_HISTORY * 9 / 10);
                }
            }
        }
        self.dirty = true;
        self.describe(url, title, icon);
    }

    /// Titles and icons arrive after the page was recorded.
    pub fn describe(&mut self, url: &str, title: &str, icon: &str) {
        if self.private {
            return;
        }
        if let Some(visit) = self.history.iter_mut().find(|visit| visit.url == url) {
            if !title.is_empty() && visit.title != title {
                visit.title = title.to_string();
                self.dirty = true;
            }
            if !icon.is_empty() && visit.icon != icon {
                visit.icon = icon.to_string();
                self.dirty = true;
            }
        }
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|bookmark| bookmark.url == url)
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str, icon: &str) {
        self.reload_bookmarks();
        if self.is_bookmarked(url) {
            self.bookmarks.retain(|bookmark| bookmark.url != url);
        } else {
            self.bookmarks.push(Bookmark {
                url: url.to_string(),
                title: title.to_string(),
                icon: icon.to_string(),
            });
        }
        if let Err(error) = write(&self.dir.join("bookmarks.json"), &self.bookmarks) {
            eprintln!("cannot save bookmarks: {error}");
        }
    }

    /// History entries matching the typed text, best first.
    pub fn suggest(&self, text: &str, limit: usize) -> Vec<&Visit> {
        let text = text.trim().to_lowercase();
        if text.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u64, &Visit)> = self
            .history
            .iter()
            .filter_map(|visit| {
                let score = if bare(&visit.url).to_lowercase().starts_with(&text) {
                    // Prefer the site itself over a deep page on it.
                    1_000_000 + if is_root(&visit.url) { 500_000 } else { 0 }
                } else if visit.title.to_lowercase().contains(&text) || visit.url.to_lowercase().contains(&text) {
                    0
                } else {
                    return None;
                };
                Some((score + u64::from(visit.visits.min(1000)) * 100, visit))
            })
            .collect();
        found.sort_by_key(|(score, visit)| std::cmp::Reverse((*score, visit.last)));
        found.into_iter().take(limit).map(|(_, visit)| visit).collect()
    }

    /// The most visited page of each of the most visited sites.
    pub fn top_sites(&self, limit: usize) -> Vec<&Visit> {
        let mut visits: Vec<&Visit> = self.history.iter().collect();
        visits.sort_by_key(|visit| std::cmp::Reverse((visit.visits, visit.last)));
        let mut seen = HashSet::new();
        visits
            .into_iter()
            .filter(|visit| nav::host(&visit.url).is_some_and(|host| seen.insert(host)))
            .take(limit)
            .collect()
    }
}

/// URL without scheme and `www.`.
pub fn bare(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.strip_prefix("www.").unwrap_or(rest)
}

fn is_root(url: &str) -> bool {
    bare(url).trim_end_matches('/').find('/').is_none()
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            // Keep the unreadable file instead of overwriting it on the next save.
            eprintln!("{} is damaged: {error}", path.display());
            let _ = fs::rename(path, path.with_extension("damaged"));
            None
        }
    }
}

fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_vec(value)?)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::load(Path::new("does-not-exist"), false)
    }

    /// An empty folder of its own for each test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustychromix-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sessions_round_trip() {
        let dir = folder("session");
        let tab = SavedTab { url: "https://a.com/".into(), title: "A".into(), icon: String::new() };
        Store::load(&dir, false).save_session(Session { active: 0, tabs: vec![tab] });
        let session = Store::load(&dir, false).last_session();
        assert_eq!(session.tabs[0].title, "A");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incognito_writes_only_bookmarks() {
        let dir = folder("private");
        let mut store = Store::load(&dir, true);
        store.visit("https://secret.com/", "Secret", "");
        store.touch();
        store.save();
        store.save_session(Session { active: 1, tabs: Vec::new() });
        assert!(store.history.is_empty());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        store.toggle_bookmark("https://a.com/", "A", "");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn suggestions_prefer_the_site_over_its_pages() {
        let mut store = store();
        for _ in 0..5 {
            store.visit("https://www.youtube.com/watch?v=1", "Video", "");
        }
        store.visit("https://www.youtube.com/", "YouTube", "");
        store.visit("https://example.com/", "About youtube", "");
        let urls: Vec<_> = store.suggest("you", 5).iter().map(|visit| visit.url.as_str()).collect();
        assert_eq!(urls, ["https://www.youtube.com/", "https://www.youtube.com/watch?v=1", "https://example.com/"]);
    }

    #[test]
    fn top_sites_list_each_host_once() {
        let mut store = store();
        store.visit("https://a.com/1", "", "");
        store.visit("https://a.com/2", "", "");
        store.visit("https://a.com/2", "", "");
        store.visit("https://b.com/", "", "");
        let urls: Vec<_> = store.top_sites(8).iter().map(|visit| visit.url.as_str()).collect();
        assert_eq!(urls, ["https://a.com/2", "https://b.com/"]);
    }

    #[test]
    fn bookmarks_toggle() {
        let dir = folder("bookmarks");
        let mut store = Store::load(&dir, false);
        store.toggle_bookmark("https://a.com/", "A", "");
        assert!(store.is_bookmarked("https://a.com/"));
        store.toggle_bookmark("https://a.com/", "A", "");
        assert!(!store.is_bookmarked("https://a.com/"));
        fs::remove_dir_all(dir).unwrap();
    }
}
