#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod nav;
mod pages;
mod shields;
mod store;
mod update;
mod view;
mod win;

use serde::Deserialize;
use serde_json::json;
use shields::Shields;
use std::{
    cell::RefCell,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command as Process,
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};
use store::{SavedTab, Session, Store};
use update::Release;
use view::{Bus, Event, NewWindow, Page, Shortcut, TabId, View, Wake, flag, text};
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Controller, ICoreWebView2Environment};
use windows::Win32::Foundation::{HWND, RECT};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    platform::windows::{IconExtWindows, WindowAttributesExtWindows},
    window::{Fullscreen, Icon, ResizeDirection, Theme, Window, WindowId},
};

// Logical heights; ui.html uses the same numbers.
const TABS: f64 = 41.0;
const TOOLBAR: f64 = 43.0;
const BAR: f64 = 33.0;

/// Command line switch for a private window.
const INCOGNITO: &str = "--incognito";
const TICK: Duration = Duration::from_secs(15);
/// Above this physical memory load, background tabs are unloaded early.
const HIGH_MEMORY_LOAD: u32 = 88;
const ZOOM_STEPS: [f64; 15] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// How far a background tab has been put to sleep.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Sleep {
    Awake,
    Trimmed,
    Suspended,
}

struct Tab {
    id: TabId,
    url: String,
    title: String,
    icon: String,
    loading: bool,
    playing: bool,
    muted: bool,
    /// `None` while the view is being created and after the tab was unloaded.
    view: Option<View>,
    creating: bool,
    page: Rc<Page>,
    pending: Option<NewWindow>,
    sleep: Sleep,
    last_active: Instant,
    crashed: Option<Instant>,
}

struct App {
    proxy: EventLoopProxy<Wake>,
    bus: Rc<Bus>,
    data: PathBuf,
    private: bool,
    store: Rc<RefCell<Store>>,
    shields: Rc<Shields>,
    // Views are dropped before the window that hosts them.
    ui: Option<View>,
    tabs: Vec<Tab>,
    environment: Option<ICoreWebView2Environment>,
    window: Option<Window>,
    host: HWND,
    active: TabId,
    next_id: TabId,
    closed: Vec<String>,
    popup: Option<[f64; 4]>,
    ui_ready: bool,
    ui_focused: bool,
    page_fullscreen: bool,
    minimized: bool,
    dirty: bool,
    /// Why the browser is closing, once it is.
    quit: Option<&'static str>,
    next_tick: Instant,
    start: Vec<String>,
    splash: Option<HWND>,
    update: Option<Release>,
    /// Recent crashes of the UI or the engine.
    failures: Vec<Instant>,
}

/// Commands from the UI page.
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Command {
    Ready,
    Activate { id: TabId },
    Close { id: TabId },
    Move { id: TabId, index: usize },
    Mute { id: TabId },
    Open { url: String, background: bool },
    Go { text: String, search: bool },
    Suggest { text: String },
    Popup { rect: Option<[f64; 4]> },
    Zoom { step: i32 },
    NewTab,
    Incognito,
    Reopen,
    Back,
    Forward,
    Reload,
    HardReload,
    Stop,
    Home,
    Bookmark,
    ToggleBar,
    ToggleShields,
    History,
    About,
    Update,
    DefaultBrowser,
    Downloads,
    Print,
    Devtools,
    ClearData,
    Fullscreen,
    FocusPage,
    Minimize,
    Maximize,
    Drag,
    ResizeTop,
    Quit,
}

impl App {
    fn new(proxy: EventLoopProxy<Wake>, data: PathBuf, private: bool, start: Vec<String>) -> Self {
        let store = Store::load(&data, private);
        let shields = Shields::new(store.settings.shields_off.clone(), store.settings.total_blocked);
        Self {
            bus: Bus::new(proxy.clone()),
            proxy,
            data,
            private,
            store: Rc::new(RefCell::new(store)),
            shields: Rc::new(shields),
            ui: None,
            tabs: Vec::new(),
            environment: None,
            window: None,
            host: HWND::default(),
            active: 0,
            next_id: 1,
            closed: Vec::new(),
            popup: None,
            ui_ready: false,
            ui_focused: true,
            page_fullscreen: false,
            minimized: false,
            dirty: true,
            quit: None,
            next_tick: Instant::now() + TICK,
            start,
            splash: None,
            update: None,
            failures: Vec::new(),
        }
    }

    fn window(&self) -> &Window {
        self.window.as_ref().expect("the window exists while the loop runs")
    }

    fn handle(&self) -> HWND {
        match self.window().window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as _),
            _ => unreachable!("this is a Windows program"),
        }
    }

    fn index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    fn tab(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    fn current(&self) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == self.active)
    }

    fn view(&self) -> Option<&View> {
        self.current()?.view.as_ref()
    }

    // ---- layout ----

    fn is_fullscreen(&self) -> bool {
        self.window().fullscreen().is_some()
    }

    fn layout(&self) {
        let size = self.window().inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let scale = self.window().scale_factor();
        let (width, height) = (size.width as i32, size.height as i32);
        let show_bar = self.store.borrow().settings.show_bookmarks_bar && !self.store.borrow().bookmarks.is_empty();
        let logical = TABS + TOOLBAR + if show_bar { BAR } else { 0.0 };
        let hidden = self.is_fullscreen();
        let bar = (logical * scale).round() as i32;

        let popup = self.popup.map(|[x, y, w, h]| {
            let px = |value: f64| (value * scale).round() as i32;
            let rect = RECT { left: px(x), top: px(y), right: px(x + w), bottom: px(y + h).min(height) };
            (rect, px(10.0))
        });
        let ui_height = win::place_host(self.host, width, bar, popup, !hidden);
        if let Some(ui) = &self.ui {
            ui.place(RECT { left: 0, top: 0, right: width, bottom: ui_height });
        }
        if let Some(view) = self.view() {
            view.place(RECT { left: 0, top: if hidden { 0 } else { bar }, right: width, bottom: height });
        }
        if let Some(splash) = self.splash {
            win::place_splash(splash, width, height);
        }
    }

    // ---- tabs ----

    fn add_tab(&mut self, url: String, index: Option<usize>, pending: Option<NewWindow>) -> TabId {
        let id = self.insert_tab(SavedTab { url, title: String::new(), icon: String::new() }, index, pending);
        self.create_view(id);
        id
    }

    /// Adds a tab without loading it; that happens when it is activated.
    fn insert_tab(&mut self, saved: SavedTab, index: Option<usize>, pending: Option<NewWindow>) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        let tab = Tab {
            id,
            url: saved.url,
            title: saved.title,
            icon: saved.icon,
            loading: false,
            playing: false,
            muted: false,
            view: None,
            creating: false,
            page: Rc::default(),
            pending,
            sleep: Sleep::Awake,
            last_active: Instant::now(),
            crashed: None,
        };
        self.tabs.insert(index.unwrap_or(self.tabs.len()).min(self.tabs.len()), tab);
        self.dirty = true;
        id
    }

    /// Opens the tabs of the last session, asleep except for the active one, and the requested pages.
    fn open_first_tabs(&mut self) {
        let mut active = None;
        if !self.private && self.store.borrow().settings.restore_tabs {
            let session = self.store.borrow().last_session();
            for (index, saved) in session.tabs.into_iter().enumerate() {
                let id = self.insert_tab(saved, None, None);
                if index == session.active || active.is_none() {
                    active = Some(id);
                }
            }
        }
        for url in std::mem::take(&mut self.start) {
            active = Some(self.add_tab(url, None, None));
        }
        let active = active.unwrap_or_else(|| self.add_tab(nav::new_tab_url(), None, None));
        self.activate(active);
    }

    fn session(&self) -> Session {
        let mut session = Session::default();
        for tab in &self.tabs {
            if tab.url == "about:blank" || tab.url.starts_with("data:") {
                continue;
            }
            let url = nav::crashed_page(&tab.url).unwrap_or_else(|| tab.url.clone());
            if tab.id == self.active {
                session.active = session.tabs.len();
            }
            session.tabs.push(SavedTab { url, title: tab.title.clone(), icon: tab.icon.clone() });
        }
        session
    }

    /// The program was started again while this window is open.
    fn started_again(&mut self, urls: &str) {
        let urls: Vec<String> = urls.lines().filter_map(nav::resolve).collect();
        if self.environment.is_none() {
            self.start.extend(urls);
            return;
        }
        if urls.is_empty() && self.private {
            self.new_tab();
        }
        for url in urls {
            self.open(url, false);
        }
        if self.ui_ready {
            self.window().set_minimized(false);
            self.window().focus_window();
        }
    }

    fn create_view(&mut self, id: TabId) {
        let (parent, private) = (self.handle(), self.private);
        let (Some(environment), bus) = (self.environment.clone(), self.bus.clone()) else { return };
        let Some(tab) = self.tab(id) else { return };
        if tab.view.is_some() || tab.creating {
            return;
        }
        tab.creating = true;
        tab.loading = nav::is_web(&tab.url);
        tab.sleep = Sleep::Awake;
        if let Err(error) = view::create_view(&environment, parent, Some(id), private, &bus) {
            tab.creating = false;
            eprintln!("cannot create a tab: {error}");
        }
    }

    fn created(&mut self, id: TabId, controller: ICoreWebView2Controller) {
        let Some(environment) = self.environment.clone() else { return };
        let view = match View::new(controller) {
            Ok(view) => view,
            Err(error) => return eprintln!("cannot use a new tab: {error}"),
        };
        let (bus, shields, store) = (self.bus.clone(), self.shields.clone(), self.store.clone());
        let is_active = self.active == id;
        // The tab can be gone by now; dropping the view closes it.
        let Some(tab) = self.tab(id) else { return };
        tab.creating = false;
        if let Err(error) = view.setup_tab(id, &environment, &bus, &tab.page, &shields, &store) {
            eprintln!("cannot set up a tab: {error}");
        }
        view.set_visible(is_active);
        match tab.pending.take() {
            Some(window) => {
                if let Err(error) = window.give(&view) {
                    eprintln!("cannot attach a new window: {error}");
                }
            }
            None => view.navigate(&tab.url),
        }
        tab.view = Some(view);
        self.layout();
        self.dirty = true;
    }

    fn activate(&mut self, id: TabId) {
        if self.index(id).is_none() {
            return;
        }
        let previous = self.active;
        self.active = id;
        if self.window().fullscreen().is_some() && self.page_fullscreen {
            self.set_fullscreen(false);
        }
        let visible = !self.minimized;
        if let Some(tab) = self.tab(id) {
            tab.last_active = Instant::now();
            match &tab.view {
                Some(view) => {
                    if tab.sleep != Sleep::Awake {
                        view.set_low_memory(false);
                    }
                    view.set_visible(visible);
                    tab.sleep = Sleep::Awake;
                }
                None => self.create_view(id),
            }
        }
        self.layout();
        // Hide the old page last so the window never shows an empty area.
        if previous != id
            && let Some(tab) = self.tab(previous)
        {
            tab.last_active = Instant::now();
            if let Some(view) = &tab.view {
                view.set_visible(false);
            }
        }
        self.dirty = true;
    }

    /// Focuses the page, or the address bar on an empty tab.
    fn focus_content(&mut self) {
        let empty = self.current().is_none_or(|tab| tab.url == nav::new_tab_url());
        if empty {
            self.focus_address();
        } else if let Some(view) = self.view() {
            view.focus();
        }
    }

    fn focus_address(&self) {
        if let Some(ui) = &self.ui {
            ui.focus();
            ui.run("focusAddress()");
        }
    }

    fn open(&mut self, url: String, background: bool) {
        let index = self.index(self.active).map(|index| index + 1);
        let id = self.add_tab(url, index, None);
        if !background {
            self.activate(id);
            self.focus_content();
        }
    }

    fn new_tab(&mut self) {
        let id = self.add_tab(nav::new_tab_url(), None, None);
        self.activate(id);
        self.focus_content();
    }

    /// Pages that exist once are reused instead of opened again.
    fn open_internal(&mut self, url: String) {
        match self.tabs.iter().find(|tab| tab.url == url).map(|tab| tab.id) {
            Some(id) => {
                self.activate(id);
                if let Some(view) = self.view() {
                    view.navigate(&url);
                }
            }
            None => self.open(url, false),
        }
    }

    fn close(&mut self, id: TabId) {
        let Some(index) = self.index(id) else { return };
        let tab = self.tabs.remove(index);
        if nav::is_web(&tab.url) {
            self.closed.push(tab.url.clone());
            if self.closed.len() > 25 {
                self.closed.remove(0);
            }
        }
        if self.tabs.is_empty() {
            self.quit = Some("last tab closed");
        } else if self.active == id {
            let next = self.tabs[index.min(self.tabs.len() - 1)].id;
            self.activate(next);
            self.focus_content();
        }
        self.dirty = true;
    }

    fn go(&mut self, url: String) {
        let id = self.active;
        let Some(tab) = self.tab(id) else { return };
        tab.url = url;
        match &tab.view {
            Some(view) => {
                tab.loading = true;
                view.navigate(&tab.url);
                view.focus();
            }
            None => self.create_view(id),
        }
        self.dirty = true;
    }

    fn step_tab(&mut self, step: isize) {
        if let Some(index) = self.index(self.active) {
            let next = (index as isize + step).rem_euclid(self.tabs.len() as isize) as usize;
            self.activate(self.tabs[next].id);
            self.focus_content();
        }
    }

    /// Reads the state of a tab back from its view.
    fn refresh(&mut self, id: TabId) {
        let store = self.store.clone();
        let Some(tab) = self.tab(id) else { return };
        let Some(view) = &tab.view else { return };
        let url = text(|value| unsafe { view.web.Source(value) });
        if !url.is_empty() && url != tab.url {
            // In-page navigation does not end with a "finished" event.
            let moved = !tab.loading && nav::is_web(&url);
            if nav::host(&url) != nav::host(&tab.url) {
                tab.icon.clear();
            }
            tab.url = url;
            if moved {
                store.borrow_mut().visit(&tab.url, &tab.title, &tab.icon);
            }
        }
        tab.title = text(|value| unsafe { view.web.DocumentTitle(value) });
        let icon = view.icon();
        if !icon.is_empty() {
            tab.icon = icon;
        }
        tab.playing = view.is_playing();
        tab.muted = view.is_muted();
        if nav::is_web(&tab.url) && !tab.loading {
            store.borrow_mut().describe(&tab.url, &tab.title, &tab.icon);
        }
        self.dirty = true;
    }

    fn finished(&mut self, id: TabId, good: bool) {
        let store = self.store.clone();
        self.refresh(id);
        if let Some(tab) = self.tab(id) {
            tab.loading = false;
            if good && nav::is_web(&tab.url) {
                store.borrow_mut().visit(&tab.url, &tab.title, &tab.icon);
            }
        }
    }

    // ---- crashes ----

    fn crashed(&mut self, id: TabId) {
        let active = self.active;
        let Some(tab) = self.tab(id) else { return };
        eprintln!("the page {} crashed", tab.url);
        log("a page crashed");
        tab.playing = false;
        tab.loading = false;
        if id != active {
            // Loads again when it is opened.
            tab.view = None;
        } else if let Some(view) = &tab.view {
            let again = tab.crashed.is_some_and(|time| time.elapsed() < Duration::from_secs(60));
            tab.crashed = Some(Instant::now());
            if again && nav::is_web(&tab.url) {
                view.navigate(&nav::crashed_url(&tab.url));
            } else {
                let _ = unsafe { view.web.Reload() };
            }
        }
        self.dirty = true;
    }

    /// Gives up when the browser itself keeps crashing.
    fn count_failure(&mut self) {
        self.failures.retain(|time| time.elapsed() < Duration::from_secs(60));
        self.failures.push(Instant::now());
        if self.failures.len() > 3 {
            fail("The browser engine keeps crashing. Your tabs are saved and will be back on the next start.");
        }
    }

    fn drop_ui(&mut self) {
        self.count_failure();
        self.ui = None;
        self.ui_ready = false;
        self.popup = None;
    }

    fn engine_lost(&mut self) {
        // Every view reports it; the first one is enough.
        if self.environment.is_none() {
            return;
        }
        eprintln!("the browser engine crashed");
        log("the browser engine crashed");
        self.save();
        self.drop_ui();
        self.environment = None;
        for tab in &mut self.tabs {
            tab.view = None;
            tab.creating = false;
            tab.pending = None;
            tab.loading = false;
            tab.playing = false;
        }
        self.create_environment();
    }

    fn create_environment(&self) {
        if let Err(error) = view::create_environment(&self.data.join("WebView2"), &self.bus) {
            fail(&format!(
                "The Microsoft Edge WebView2 Runtime is missing or damaged. \
                 It can be downloaded from https://go.microsoft.com/fwlink/p/?LinkId=2124703\n\n{error}"
            ));
        }
    }

    // ---- memory ----

    /// Puts background tabs to sleep step by step, and unloads old ones.
    fn tick(&mut self) {
        let (suspend, unload) = {
            let store = self.store.borrow();
            let minutes = |value: f64| Duration::from_secs_f64(value.clamp(0.05, 100_000.0) * 60.0);
            (minutes(store.settings.suspend_after_minutes), minutes(store.settings.unload_after_minutes))
        };
        let active = self.active;
        let mut oldest: Option<(usize, Duration)> = None;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let idle = tab.last_active.elapsed();
            let Some(view) = &tab.view else { continue };
            if tab.id == active || tab.loading || view.is_playing() {
                continue;
            }
            if idle >= unload {
                tab.view = None;
                self.dirty = true;
                continue;
            }
            if idle >= suspend && tab.sleep < Sleep::Suspended {
                view.suspend();
                tab.sleep = Sleep::Suspended;
            } else if idle >= suspend.min(Duration::from_secs(60)) && tab.sleep < Sleep::Trimmed {
                view.set_low_memory(true);
                tab.sleep = Sleep::Trimmed;
            }
            if idle >= Duration::from_secs(60) && oldest.is_none_or(|(_, longest)| idle > longest) {
                oldest = Some((index, idle));
            }
        }
        if let Some((index, _)) = oldest
            && win::memory_load() >= HIGH_MEMORY_LOAD
        {
            self.tabs[index].view = None;
            self.dirty = true;
        }
        self.save();
    }

    fn save(&self) {
        let mut store = self.store.borrow_mut();
        if store.settings.total_blocked != self.shields.total.get() {
            store.settings.total_blocked = self.shields.total.get();
            store.touch();
        }
        store.save();
        // Before that, the last session has not been read yet.
        if self.environment.is_some() {
            store.save_session(self.session());
        }
    }

    // ---- UI ----

    fn push_state(&mut self) {
        let (Some(ui), true) = (&self.ui, self.ui_ready) else { return };
        self.dirty = false;
        let store = self.store.borrow();
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .map(|tab| {
                json!({
                    "id": tab.id, "title": tab.title, "icon": tab.icon, "loading": tab.loading,
                    "audio": tab.playing, "muted": tab.muted, "asleep": tab.view.is_none() && !tab.creating,
                })
            })
            .collect();
        let current = self.current();
        let url = current.map(|tab| tab.url.as_str()).unwrap_or_default();
        let host = if nav::is_web(url) { nav::host(url) } else { None };
        let view = self.view();
        let state = json!({
            "tabs": tabs,
            "active": self.active,
            "private": self.private,
            "update": self.update.as_ref().map(|release| &release.version),
            "url": nav::display(url),
            "host": host,
            "loading": current.is_some_and(|tab| tab.loading),
            "back": view.is_some_and(|view| flag(|value| unsafe { view.web.CanGoBack(value) })),
            "forward": view.is_some_and(|view| flag(|value| unsafe { view.web.CanGoForward(value) })),
            "blocked": current.map_or(0, |tab| tab.page.blocked.get()),
            "shields": host.as_deref().is_none_or(|host| self.shields.enabled_for(host)),
            "ready": self.shields.is_ready(),
            "bookmarked": store.is_bookmarked(url),
            "bookmarks": store.bookmarks,
            "bar": store.settings.show_bookmarks_bar && !store.bookmarks.is_empty(),
            "maximized": self.window().is_maximized(),
            "zoom": view.map_or(1.0, View::zoom),
        });
        ui.run(&format!("update({state})"));
        let title = current.map(|tab| tab.title.as_str()).filter(|title| !title.is_empty()).unwrap_or("New Tab");
        let suffix = if self.private { " (Incognito)" } else { "" };
        self.window().set_title(&format!("{title} - Rustychromix{suffix}"));
    }

    fn set_fullscreen(&mut self, on: bool) {
        self.page_fullscreen = false;
        self.popup = None;
        self.window().set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
        self.layout();
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Ready => {
                self.ui_ready = true;
                self.dirty = true;
                self.push_state();
                if let Some(splash) = self.splash.take() {
                    win::remove_splash(splash);
                }
                self.focus_content();
            }
            Command::Activate { id } => {
                if id != self.active {
                    self.activate(id);
                    self.focus_content();
                }
            }
            Command::Close { id } => {
                // Forget the middle click that may have closed the tab.
                win::middle_clicked();
                self.close(id);
            }
            Command::Move { id, index } => {
                if let Some(from) = self.index(id) {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(index.min(self.tabs.len()), tab);
                    self.dirty = true;
                }
            }
            Command::Mute { id } => {
                if let Some(view) = self.tab(id).and_then(|tab| tab.view.as_ref()) {
                    view.toggle_mute();
                }
                self.refresh(id);
            }
            Command::Open { url, background } => {
                win::middle_clicked();
                if let Some(url) = nav::resolve(&url) {
                    self.open(url, background);
                }
            }
            Command::Go { text, search } => {
                let url = if search { Some(nav::search(&text)) } else { nav::resolve(&text) };
                if let Some(url) = url {
                    self.go(url);
                }
            }
            Command::Suggest { text } => {
                let store = self.store.borrow();
                if let Some(ui) = &self.ui {
                    ui.run(&format!("suggest({},{})", json!(text), json!(store.suggest(&text, 6))));
                }
            }
            Command::Popup { rect } => {
                self.popup = rect;
                self.layout();
            }
            Command::Zoom { step } => {
                if let Some(view) = self.view() {
                    let zoom = view.zoom();
                    let next = if step > 0 {
                        ZOOM_STEPS.iter().copied().find(|value| *value > zoom + 0.01)
                    } else {
                        ZOOM_STEPS.iter().copied().rev().find(|value| *value < zoom - 0.01)
                    };
                    if let Some(next) = next {
                        let _ = unsafe { view.controller.SetZoomFactor(next) };
                    }
                    self.dirty = true;
                }
            }
            Command::NewTab => self.shortcut(Shortcut::NewTab),
            Command::Incognito => self.shortcut(Shortcut::Incognito),
            Command::Reopen => self.shortcut(Shortcut::Reopen),
            Command::Back => self.shortcut(Shortcut::Back),
            Command::Forward => self.shortcut(Shortcut::Forward),
            Command::Reload => self.shortcut(Shortcut::Reload),
            Command::HardReload => self.shortcut(Shortcut::HardReload),
            Command::Stop => {
                if let Some(view) = self.view() {
                    let _ = unsafe { view.web.Stop() };
                }
            }
            Command::Home => self.shortcut(Shortcut::Home),
            Command::Bookmark => self.shortcut(Shortcut::Bookmark),
            Command::ToggleBar => self.shortcut(Shortcut::BookmarksBar),
            Command::ToggleShields => {
                if let Some(host) = self.current().and_then(|tab| nav::host(&tab.url)) {
                    let off = self.shields.toggle(&host);
                    {
                        let mut store = self.store.borrow_mut();
                        store.settings.shields_off = off;
                        store.touch();
                    }
                    self.shortcut(Shortcut::Reload);
                    self.dirty = true;
                }
            }
            Command::About => self.open_internal(nav::about_url()),
            Command::Update => {
                if let Some(url) = self.update.as_ref().map(|release| release.url.clone()) {
                    self.open(url, false);
                }
            }
            Command::DefaultBrowser => win::open_default_apps(),
            Command::History => self.shortcut(Shortcut::History),
            Command::Downloads => self.shortcut(Shortcut::Downloads),
            Command::Print => self.shortcut(Shortcut::Print),
            Command::Devtools => self.shortcut(Shortcut::DevTools),
            // An incognito window forgets everything when it closes.
            Command::ClearData if self.private => {}
            Command::ClearData => {
                if let Some(view) = self.view()
                    && let Err(error) = view.clear_data(&self.bus)
                {
                    eprintln!("browsing data was not cleared: {error}");
                }
            }
            Command::Fullscreen => self.shortcut(Shortcut::Fullscreen),
            Command::FocusPage => {
                if let Some(view) = self.view() {
                    view.focus();
                }
            }
            Command::Minimize => self.window().set_minimized(true),
            Command::Maximize => self.window().set_maximized(!self.window().is_maximized()),
            Command::Drag => {
                let _ = self.window().drag_window();
            }
            Command::ResizeTop => {
                let _ = self.window().drag_resize_window(ResizeDirection::North);
            }
            Command::Quit => self.quit = Some("closed from the browser UI"),
        }
    }

    fn shortcut(&mut self, shortcut: Shortcut) {
        match shortcut {
            Shortcut::NewTab => self.new_tab(),
            Shortcut::Incognito => {
                // A window of its own process; it shares the engine processes with this one.
                let started = env::current_exe().and_then(|exe| Process::new(exe).arg(INCOGNITO).spawn());
                if let Err(error) = started {
                    eprintln!("cannot open an incognito window: {error}");
                }
            }
            Shortcut::CloseTab => self.close(self.active),
            Shortcut::Reopen => {
                if let Some(url) = self.closed.pop() {
                    self.open(url, false);
                }
            }
            Shortcut::NextTab => self.step_tab(1),
            Shortcut::PreviousTab => self.step_tab(-1),
            Shortcut::Tab(index) => {
                let index = if index == 8 { self.tabs.len() - 1 } else { index };
                if let Some(id) = self.tabs.get(index).map(|tab| tab.id) {
                    self.activate(id);
                    self.focus_content();
                }
            }
            Shortcut::Address => self.focus_address(),
            Shortcut::Reload | Shortcut::HardReload
                if let Some(page) = self.current().and_then(|tab| nav::crashed_page(&tab.url)) =>
            {
                self.go(page);
            }
            Shortcut::Reload | Shortcut::HardReload | Shortcut::Back | Shortcut::Forward => {
                let id = self.active;
                if let Some(view) = self.view() {
                    let _ = unsafe {
                        match shortcut {
                            Shortcut::Reload => view.web.Reload(),
                            Shortcut::Back => view.web.GoBack(),
                            Shortcut::Forward => view.web.GoForward(),
                            _ => {
                                view.hard_reload();
                                Ok(())
                            }
                        }
                    };
                } else {
                    self.create_view(id);
                }
            }
            Shortcut::Home => self.go(nav::new_tab_url()),
            Shortcut::History => self.open_internal(nav::history_url()),
            Shortcut::Downloads => {
                if let Some(view) = self.view() {
                    view.show_downloads();
                }
            }
            Shortcut::Bookmark => {
                if let Some(tab) = self.current().filter(|tab| nav::is_web(&tab.url)) {
                    let title = if tab.title.is_empty() { &tab.url } else { &tab.title };
                    self.store.borrow_mut().toggle_bookmark(&tab.url, title, &tab.icon);
                    self.layout();
                    self.dirty = true;
                }
            }
            Shortcut::BookmarksBar => {
                {
                    let mut store = self.store.borrow_mut();
                    store.settings.show_bookmarks_bar = !store.settings.show_bookmarks_bar;
                    store.touch();
                }
                self.layout();
                self.dirty = true;
            }
            Shortcut::ClearData if self.private => {}
            Shortcut::ClearData => {
                if let Some(ui) = &self.ui {
                    ui.focus();
                    ui.run("show('clear')");
                }
            }
            Shortcut::Fullscreen => {
                let on = !self.is_fullscreen();
                self.set_fullscreen(on);
                if on && let Some(view) = self.view() {
                    view.focus();
                }
            }
            Shortcut::DevTools => {
                if let Some(view) = self.view() {
                    let _ = unsafe { view.web.OpenDevToolsWindow() };
                }
            }
            Shortcut::Print => {
                if let Some(view) = self.view() {
                    view.print();
                }
            }
            Shortcut::Quit => self.quit = Some("closed with a shortcut"),
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Environment(environment) => {
                self.environment = Some(environment.clone());
                if let Err(error) = view::create_view(&environment, self.host, None, self.private, &self.bus) {
                    fail(&format!("The browser window could not be created: {error}"));
                }
                if self.tabs.is_empty() {
                    self.open_first_tabs();
                } else {
                    // The engine was restarted.
                    self.activate(self.active);
                    for url in std::mem::take(&mut self.start) {
                        self.open(url, false);
                    }
                }
            }
            Event::Created(None, controller) => match View::new(controller) {
                Ok(ui) => {
                    if let Err(error) = ui.setup_ui(&self.bus) {
                        fail(&format!("The browser window could not be set up: {error}"));
                    }
                    // Views created in a hidden window start out hidden.
                    ui.set_visible(true);
                    self.ui = Some(ui);
                    self.layout();
                }
                Err(error) => fail(&format!("The browser window could not be used: {error}")),
            },
            Event::Created(Some(id), controller) => self.created(id, controller),
            Event::Failed(message) if self.environment.is_none() => fail(&message),
            Event::Failed(message) => eprintln!("{message}"),
            Event::Message(message) => match serde_json::from_str(&message) {
                Ok(command) => self.command(command),
                Err(error) => eprintln!("unknown command {message}: {error}"),
            },
            Event::Shortcut(shortcut) => self.shortcut(shortcut),
            Event::Changed(id) => self.refresh(id),
            Event::Finished(id, good) => self.finished(id, good),
            Event::Fullscreen(id, on) => {
                if id == self.active && on != self.is_fullscreen() {
                    self.set_fullscreen(on);
                    self.page_fullscreen = on;
                }
            }
            Event::CloseTab(id) => self.close(id),
            Event::Crashed(Some(id)) => self.crashed(id),
            Event::Crashed(None) => {
                eprintln!("the browser UI crashed");
                log("the browser UI crashed");
                self.drop_ui();
                if let Some(environment) = &self.environment
                    && let Err(error) = view::create_view(environment, self.host, None, self.private, &self.bus)
                {
                    fail(&format!("The browser window could not be created: {error}"));
                }
            }
            Event::EngineLost => self.engine_lost(),
            Event::NewWindow(window) => {
                let background = window.background;
                let index = self.index(window.opener).map(|index| index + 1);
                let id = self.add_tab(String::from("about:blank"), index, Some(window));
                if !background {
                    self.activate(id);
                }
            }
            Event::Focus(tab) => self.ui_focused = tab.is_none(),
            Event::DataCleared => {
                {
                    let mut store = self.store.borrow_mut();
                    store.history.clear();
                    store.touch();
                }
                self.closed.clear();
                self.save();
                self.shortcut(Shortcut::Reload);
            }
        }
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let icon = |size: u32| Icon::from_resource(1, Some(PhysicalSize::new(size, size))).ok();
        let attributes = Window::default_attributes()
            .with_window_icon(icon(32))
            .with_taskbar_icon(icon(256))
            .with_title("Rustychromix")
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(500.0, 300.0))
            // Shown once the startup screen covers it.
            .with_visible(false);
        match event_loop.create_window(attributes) {
            Ok(window) => self.window = Some(window),
            Err(error) => fail(&format!("The browser window could not be created: {error}")),
        }
        win::remove_title_bar(self.handle());
        let size = self.window().inner_size();
        let dark = self.private || self.window().theme() == Some(Theme::Dark);
        self.splash = win::create_splash(self.handle(), size.width as i32, size.height as i32, dark).ok();
        self.window().set_visible(true);
        match win::create_host(self.handle()) {
            Ok(host) => self.host = host,
            Err(error) => fail(&format!("The browser window could not be created: {error}")),
        }
        let proxy = self.proxy.clone();
        let receiver = move |urls| {
            let _ = proxy.send_event(Wake::Started(urls));
        };
        if let Err(error) = win::create_inbox(&inbox_name(&self.data, self.private), receiver) {
            eprintln!("cannot listen for further starts: {error}");
        }
        self.layout();
        self.create_environment();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Queue => {
                while let Some(event) = self.bus.next() {
                    self.event(event);
                }
            }
            Wake::Started(urls) => self.started_again(&urls),
            Wake::Update(release) => {
                self.update = Some(release);
                self.dirty = true;
            }
            Wake::Shields(engine) => {
                self.shields.install(*engine);
                self.dirty = true;
            }
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.quit = Some("window closed by Windows or another program"),
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if let Some(view) = self.view() {
                    view.set_visible(!self.minimized);
                }
                self.layout();
                self.dirty = true;
            }
            WindowEvent::ScaleFactorChanged { .. } => self.layout(),
            WindowEvent::Moved(_) => {
                for view in self.ui.iter().chain(self.view()) {
                    let _ = unsafe { view.controller.NotifyParentWindowPositionChanged() };
                }
            }
            WindowEvent::Focused(true) => {
                self.store.borrow_mut().reload_bookmarks();
                self.layout();
                self.dirty = true;
                let target = if self.ui_focused { self.ui.as_ref() } else { self.view() };
                if let Some(view) = target {
                    view.focus();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(reason) = self.quit {
            if !event_loop.exiting() {
                log(reason);
            }
            self.save();
            // winit finishes the current wait before it exits.
            event_loop.set_control_flow(ControlFlow::Poll);
            event_loop.exit();
            return;
        }
        if Instant::now() >= self.next_tick {
            self.tick();
            self.next_tick = Instant::now() + TICK;
        }
        if self.dirty {
            self.push_state();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}

static LOG: OnceLock<PathBuf> = OnceLock::new();

/// Notes starts, exits and errors in log.txt, never addresses. Incognito windows have no log.
fn log(message: &str) {
    let Some(path) = LOG.get() else { return };
    if fs::metadata(path).is_ok_and(|file| file.len() > 64 * 1024) {
        let _ = fs::remove_file(path);
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{} [{}] {message}", store::now(), std::process::id());
    }
}

/// Shows an error that prevents the browser from running, and exits.
fn fail(message: &str) -> ! {
    use windows::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
        core::{HSTRING, w},
    };
    log(message);
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Rustychromix"), MB_ICONERROR) };
    std::process::exit(1)
}

/// `RUSTYCHROMIX_DATA`, or `User Data` next to the program if it exists, or the local profile.
fn data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("RUSTYCHROMIX_DATA") {
        return dir.into();
    }
    if let Some(dir) = env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("User Data")))
        && dir.is_dir()
    {
        return dir;
    }
    env::var_os("LOCALAPPDATA").map_or_else(env::temp_dir, PathBuf::from).join("Rustychromix")
}

/// Each profile has at most one normal and one incognito window.
fn inbox_name(data: &Path, private: bool) -> String {
    let data = fs::canonicalize(data).unwrap_or_else(|_| data.to_path_buf());
    format!("{}{}", data.display().to_string().to_lowercase(), if private { INCOGNITO } else { "" })
}

fn main() {
    let data = data_dir();
    if let Err(error) = fs::create_dir_all(&data) {
        fail(&format!("The folder {} could not be created: {error}", data.display()));
    }
    let (switches, addresses): (Vec<String>, Vec<String>) = env::args().skip(1).partition(|text| text.starts_with("--"));
    let private = switches.iter().any(|switch| switch == INCOGNITO);
    let start: Vec<String> = addresses.iter().filter_map(|address| nav::resolve(address)).collect();
    if win::send_to_running(&inbox_name(&data, private), &start.join("\n")) {
        return;
    }

    let event_loop = match EventLoop::<Wake>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => fail(&format!("The browser could not start: {error}")),
    };
    let proxy = event_loop.create_proxy();
    let lists = data.join("Filters");
    if !private {
        let _ = LOG.set(data.join("log.txt"));
        log(&format!("started, version {}", update::VERSION));
        let print = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            log(&format!("internal error: {panic}"));
            print(panic);
        }));
    }
    win::mark_running();
    if !private {
        let news = proxy.clone();
        std::thread::spawn(move || {
            update::watch(|release| {
                let _ = news.send_event(Wake::Update(release));
            });
        });
    }
    let ready = proxy.clone();
    std::thread::spawn(move || {
        shields::load(&lists, !private, |engine| {
            let _ = ready.send_event(Wake::Shields(Box::new(engine)));
        });
    });
    let mut app = App::new(proxy, data, private, start);
    if let Err(error) = event_loop.run_app(&mut app) {
        fail(&format!("The browser stopped: {error}"));
    }
}
