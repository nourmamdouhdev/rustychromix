//! WebView2 plumbing. Handlers only record what happened and post an [`Event`];
//! all decisions are made on the event loop, because WebView2 does not allow
//! creating or closing views from inside its own callbacks.

use crate::{
    nav, pages,
    shields::{Cosmetics, Shields, Verdict},
    store::Store,
    update::Release,
    win,
};
use adblock::Engine;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::Path,
    rc::Rc,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        UI::Shell::SHCreateMemStream,
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};
use winit::event_loop::EventLoopProxy;

pub type TabId = u32;

/// Messages that reach the event loop from outside of it.
pub enum Wake {
    Queue,
    Shields(Box<Engine>),
    /// The program was started again, with these addresses (one per line).
    Started(String),
    Update(Release),
}

pub enum Event {
    Environment(ICoreWebView2Environment),
    /// `None` is the browser UI.
    Created(Option<TabId>, ICoreWebView2Controller),
    Failed(String),
    Message(String),
    Shortcut(Shortcut),
    Changed(TabId),
    Finished(TabId, bool),
    Fullscreen(TabId, bool),
    CloseTab(TabId),
    /// The process that showed this view crashed; `None` is the browser UI.
    Crashed(Option<TabId>),
    /// The main engine process is gone, and all views with it.
    EngineLost,
    NewWindow(NewWindow),
    Focus(Option<TabId>),
    DataCleared,
}

/// A page asked for a new window; it waits until it is given a view.
pub struct NewWindow {
    pub opener: TabId,
    pub background: bool,
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl NewWindow {
    pub fn give(self, view: &View) -> Result<()> {
        unsafe {
            self.args.SetNewWindow(&view.web)?;
            self.args.SetHandled(true)?;
            self.deferral.Complete()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shortcut {
    NewTab,
    Incognito,
    CloseTab,
    Reopen,
    NextTab,
    PreviousTab,
    /// Zero-based; 8 is always the last tab.
    Tab(usize),
    Address,
    Reload,
    HardReload,
    Back,
    Forward,
    Home,
    History,
    Downloads,
    Bookmark,
    BookmarksBar,
    ClearData,
    Fullscreen,
    DevTools,
    Print,
    Quit,
}

/// Queue shared by all callbacks. Everything here lives on the UI thread.
pub struct Bus {
    queue: RefCell<VecDeque<Event>>,
    proxy: EventLoopProxy<Wake>,
}

impl Bus {
    pub fn new(proxy: EventLoopProxy<Wake>) -> Rc<Self> {
        Rc::new(Self { queue: RefCell::default(), proxy })
    }

    pub fn post(&self, event: Event) {
        self.queue.borrow_mut().push_back(event);
        let _ = self.proxy.send_event(Wake::Queue);
    }

    pub fn next(&self) -> Option<Event> {
        self.queue.borrow_mut().pop_front()
    }
}

/// What the request filter needs to know about the page in a tab.
#[derive(Default)]
pub struct Page {
    pub url: RefCell<String>,
    pub blocked: Cell<u32>,
    cosmetics: RefCell<Cosmetics>,
    script: RefCell<Option<String>>,
    generation: Cell<u32>,
}

pub struct View {
    pub controller: ICoreWebView2Controller,
    pub web: ICoreWebView2,
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = unsafe { self.controller.Close() };
    }
}

pub fn text(read: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut value = PWSTR::null();
    match read(&mut value) {
        Ok(()) => take_pwstr(value),
        Err(_) => String::new(),
    }
}

pub fn flag(read: impl FnOnce(*mut BOOL) -> Result<()>) -> bool {
    let mut value = BOOL::default();
    read(&mut value).is_ok() && value.as_bool()
}

/// Version of the installed engine, empty if there is none.
pub fn engine_version() -> String {
    text(|value| unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), value) })
}

pub fn create_environment(data: &Path, bus: &Rc<Bus>) -> Result<()> {
    let options = CoreWebView2EnvironmentOptions::default();
    // The out-of-process Edge menus look out of place here.
    let arguments = "--disable-features=msWebOOUI,msPdfOOUI".to_string();
    unsafe { options.set_additional_browser_arguments(arguments) };
    let bus = bus.clone();
    let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, environment| {
        bus.post(match (result, environment) {
            (Ok(()), Some(environment)) => Event::Environment(environment),
            (result, _) => Event::Failed(format!("WebView2 did not start: {result:?}")),
        });
        Ok(())
    }));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(data),
            &ICoreWebView2EnvironmentOptions::from(options),
            &done,
        )
    }
}

pub fn create_view(
    environment: &ICoreWebView2Environment,
    parent: HWND,
    tab: Option<TabId>,
    private: bool,
    bus: &Rc<Bus>,
) -> Result<()> {
    let bus = bus.clone();
    let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
        bus.post(match (result, controller) {
            (Ok(()), Some(controller)) => Event::Created(tab, controller),
            (result, _) => Event::Failed(format!("a page view could not be created: {result:?}")),
        });
        Ok(())
    }));
    unsafe {
        if !private {
            return environment.CreateCoreWebView2Controller(parent, &done);
        }
        // Without support for private mode this fails; it must not fall back to the normal profile.
        let environment = environment.cast::<ICoreWebView2Environment10>()?;
        let options = environment.CreateCoreWebView2ControllerOptions()?;
        options.SetIsInPrivateModeEnabled(true)?;
        environment.CreateCoreWebView2ControllerWithOptions(parent, &options, &done)
    }
}

impl View {
    pub fn new(controller: ICoreWebView2Controller) -> Result<Self> {
        let web = unsafe { controller.CoreWebView2()? };
        Ok(Self { controller, web })
    }

    pub fn navigate(&self, url: &str) {
        if let Err(error) = unsafe { self.web.Navigate(&HSTRING::from(url)) } {
            eprintln!("cannot open {url}: {error}");
        }
    }

    pub fn run(&self, script: &str) {
        let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { self.web.ExecuteScript(&HSTRING::from(script), &done) };
    }

    pub fn place(&self, bounds: RECT) {
        let _ = unsafe { self.controller.SetBounds(bounds) };
    }

    pub fn set_visible(&self, visible: bool) {
        let _ = unsafe { self.controller.SetIsVisible(visible) };
    }

    pub fn focus(&self) {
        let _ = unsafe { self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }

    pub fn zoom(&self) -> f64 {
        let mut zoom = 1.0;
        let _ = unsafe { self.controller.ZoomFactor(&mut zoom) };
        zoom
    }

    /// Asks Chromium to drop caches it can rebuild.
    pub fn set_low_memory(&self, low: bool) {
        if let Ok(web) = self.web.cast::<ICoreWebView2_19>() {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = unsafe { web.SetMemoryUsageTargetLevel(level) };
        }
    }

    /// Freezes a hidden page. It continues by itself once it is visible again.
    pub fn suspend(&self) {
        if let Ok(web) = self.web.cast::<ICoreWebView2_3>() {
            let done = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = unsafe { web.TrySuspend(&done) };
        }
    }

    pub fn is_playing(&self) -> bool {
        self.web
            .cast::<ICoreWebView2_8>()
            .is_ok_and(|web| flag(|value| unsafe { web.IsDocumentPlayingAudio(value) }))
    }

    pub fn is_muted(&self) -> bool {
        self.web.cast::<ICoreWebView2_8>().is_ok_and(|web| flag(|value| unsafe { web.IsMuted(value) }))
    }

    pub fn toggle_mute(&self) {
        if let Ok(web) = self.web.cast::<ICoreWebView2_8>() {
            let _ = unsafe { web.SetIsMuted(!self.is_muted()) };
        }
    }

    pub fn icon(&self) -> String {
        self.web
            .cast::<ICoreWebView2_15>()
            .map_or_else(|_| String::new(), |web| text(|value| unsafe { web.FaviconUri(value) }))
    }

    pub fn show_downloads(&self) {
        if let Ok(web) = self.web.cast::<ICoreWebView2_9>() {
            let _ = unsafe { web.OpenDefaultDownloadDialog() };
        }
    }

    pub fn print(&self) {
        if let Ok(web) = self.web.cast::<ICoreWebView2_16>() {
            let _ = unsafe { web.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER) };
        }
    }

    pub fn hard_reload(&self) {
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { self.web.CallDevToolsProtocolMethod(w!("Page.reload"), w!(r#"{"ignoreCache":true}"#), &done) };
    }

    pub fn clear_data(&self, bus: &Rc<Bus>) -> Result<()> {
        let bus = bus.clone();
        let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
            bus.post(match result {
                Ok(()) => Event::DataCleared,
                Err(error) => Event::Failed(format!("browsing data was not cleared: {error}")),
            });
            Ok(())
        }));
        unsafe {
            let profile = self.web.cast::<ICoreWebView2_13>()?.Profile()?;
            profile.cast::<ICoreWebView2Profile2>()?.ClearBrowsingDataAll(&done)
        }
    }

    fn watch_keys_and_focus(&self, tab: Option<TabId>, bus: &Rc<Bus>) -> Result<()> {
        let mut token = 0;
        let keys = bus.clone();
        let focus = bus.clone();
        unsafe {
            self.controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.KeyEventKind(&mut kind)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                        return Ok(());
                    }
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
                    let (control, shift, alt) = win::modifiers();
                    if let Some(shortcut) = shortcut(key, control, shift, alt) {
                        args.SetHandled(true)?;
                        keys.post(Event::Shortcut(shortcut));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            self.controller.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    focus.post(Event::Focus(tab));
                    Ok(())
                })),
                &mut token,
            )
        }
    }

    fn watch_crashes(&self, tab: Option<TabId>, bus: &Rc<Bus>) -> Result<()> {
        let mut token = 0;
        let bus = bus.clone();
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            unsafe { args.ProcessFailedKind(&mut kind)? };
            // Chromium restarts the graphics and helper processes by itself.
            match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => bus.post(Event::EngineLost),
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => bus.post(Event::Crashed(tab)),
                _ => {}
            }
            Ok(())
        }));
        unsafe { self.web.add_ProcessFailed(&handler, &mut token) }
    }

    pub fn setup_ui(&self, bus: &Rc<Bus>) -> Result<()> {
        self.watch_crashes(None, bus)?;
        self.watch_keys_and_focus(None, bus)?;
        let mut token = 0;
        let bus = bus.clone();
        unsafe {
            let settings = self.web.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
            settings.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(false)?;
            self.web.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        bus.post(Event::Message(text(|value| args.TryGetWebMessageAsString(value))));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            self.web.NavigateToString(&HSTRING::from(include_str!("ui.html")))
        }
    }

    pub fn setup_tab(
        &self,
        tab: TabId,
        environment: &ICoreWebView2Environment,
        bus: &Rc<Bus>,
        page: &Rc<Page>,
        shields: &Rc<Shields>,
        store: &Rc<RefCell<Store>>,
    ) -> Result<()> {
        self.watch_keys_and_focus(Some(tab), bus)?;
        self.watch_crashes(Some(tab), bus)?;
        self.filter_requests(environment, page, shields, store, bus, tab)?;
        self.apply_cosmetics(page, shields)?;
        let mut token = 0;
        unsafe {
            if let Ok(settings) = self.web.Settings()?.cast::<ICoreWebView2Settings4>() {
                settings.SetIsPasswordAutosaveEnabled(!store.borrow().private)?;
            }

            let changed = || {
                let bus = bus.clone();
                move || bus.post(Event::Changed(tab))
            };
            let post = changed();
            self.web.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, _| {
                    post();
                    Ok(())
                })),
                &mut token,
            )?;
            let post = changed();
            self.web.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                    post();
                    Ok(())
                })),
                &mut token,
            )?;
            let post = changed();
            self.web.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(move |_, _| {
                    post();
                    Ok(())
                })),
                &mut token,
            )?;
            if let Ok(web) = self.web.cast::<ICoreWebView2_15>() {
                let post = changed();
                web.add_FaviconChanged(
                    &FaviconChangedEventHandler::create(Box::new(move |_, _| {
                        post();
                        Ok(())
                    })),
                    &mut token,
                )?;
            }
            if let Ok(web) = self.web.cast::<ICoreWebView2_8>() {
                let post = changed();
                web.add_IsDocumentPlayingAudioChanged(
                    &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |_, _| {
                        post();
                        Ok(())
                    })),
                    &mut token,
                )?;
            }

            let done = bus.clone();
            self.web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let good = args.is_some_and(|args| flag(|value| args.IsSuccess(value)));
                    done.post(Event::Finished(tab, good));
                    Ok(())
                })),
                &mut token,
            )?;
            let full = bus.clone();
            self.web.add_ContainsFullScreenElementChanged(
                &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |web, _| {
                    let on = web.is_some_and(|web| flag(|value| web.ContainsFullScreenElement(value)));
                    full.post(Event::Fullscreen(tab, on));
                    Ok(())
                })),
                &mut token,
            )?;
            let close = bus.clone();
            self.web.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    close.post(Event::CloseTab(tab));
                    Ok(())
                })),
                &mut token,
            )?;
            let windows = bus.clone();
            self.web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    if !flag(|value| args.IsUserInitiated(value)) {
                        // Pop-up blocker.
                        return args.SetHandled(true);
                    }
                    let (control, shift, _) = win::modifiers();
                    windows.post(Event::NewWindow(NewWindow {
                        opener: tab,
                        background: (control || win::middle_clicked()) && !shift,
                        deferral: args.GetDeferral()?,
                        args,
                    }));
                    Ok(())
                })),
                &mut token,
            )
        }
    }

    /// Serves internal pages and drops ads and trackers.
    fn filter_requests(
        &self,
        environment: &ICoreWebView2Environment,
        page: &Rc<Page>,
        shields: &Rc<Shields>,
        store: &Rc<RefCell<Store>>,
        bus: &Rc<Bus>,
        tab: TabId,
    ) -> Result<()> {
        let (environment, page, shields, store, bus) =
            (environment.clone(), page.clone(), shields.clone(), store.clone(), bus.clone());
        let mut token = 0;
        unsafe {
            match self.web.cast::<ICoreWebView2_22>() {
                Ok(web) => web.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?,
                Err(_) => self.web.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
            }
            self.web.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let request = args.Request()?;
                    let url = text(|value| request.Uri(value));
                    if url.starts_with(nav::INTERNAL) {
                        let html = pages::render(&url, &store.borrow(), shields.total.get());
                        let (status, body) = html.map_or((404, String::new()), |html| (200, html));
                        let headers = "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\n\
                            Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; \
                            img-src https: data:; form-action https:; frame-ancestors 'none'";
                        return args.SetResponse(&respond(&environment, status, headers, body.as_bytes())?);
                    }
                    if !nav::is_web(&url) {
                        return Ok(());
                    }
                    let source = page.url.borrow();
                    let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                    args.ResourceContext(&mut context)?;
                    let is_page = context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && url == *source;
                    let host = nav::host(&source).unwrap_or_default();
                    if is_page || !shields.enabled_for(&host) {
                        return Ok(());
                    }
                    let response = match shields.check(&url, &source, kind(context)) {
                        Verdict::Allow => return Ok(()),
                        // A frame stays empty instead of showing an error page.
                        Verdict::Block if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => {
                            respond(&environment, 403, "", b"")?
                        }
                        // WebView2 cannot cancel a request, and pages can take any answer, even an error,
                        // as a sign that the server was reached. Chromium refuses this redirect, so the
                        // request fails like one without a connection.
                        Verdict::Block => respond(&environment, 307, "Location: data:,", b"")?,
                        Verdict::Replace { mime, body } => {
                            let headers = format!("Content-Type: {mime}\r\nAccess-Control-Allow-Origin: *");
                            respond(&environment, 200, &headers, &body)?
                        }
                    };
                    page.blocked.set(page.blocked.get() + 1);
                    bus.post(Event::Changed(tab));
                    args.SetResponse(&response)
                })),
                &mut token,
            )
        }
    }

    /// Hides leftover ad frames and runs the lists' scripts before the page's own.
    fn apply_cosmetics(&self, page: &Rc<Page>, shields: &Rc<Shields>) -> Result<()> {
        let mut token = 0;
        let (start_page, start_shields) = (page.clone(), shields.clone());
        unsafe {
            self.web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |web, args| {
                    let (Some(web), Some(args)) = (web, args) else { return Ok(()) };
                    let url = text(|value| args.Uri(value));
                    if !flag(|value| args.IsRedirected(value)) {
                        start_page.blocked.set(0);
                    }
                    start_page.url.replace(url.clone());
                    let host = nav::host(&url).unwrap_or_default();
                    let cosmetics = if nav::is_web(&url) && start_shields.enabled_for(&host) {
                        start_shields.cosmetics(&url)
                    } else {
                        Cosmetics::default()
                    };
                    if let Some(id) = start_page.script.take() {
                        web.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id))?;
                    }
                    let generation = start_page.generation.get().wrapping_add(1);
                    start_page.generation.set(generation);
                    if !cosmetics.css.is_empty() || !cosmetics.script.is_empty() {
                        // The script also runs in frames and must not act on other sites.
                        // `scriptletGlobals` is a name uBlock's scriptlets expect.
                        let script = format!(
                            "(() => {{\nif (location.hostname !== {}) return;\n{}\nconst scriptletGlobals = {{}};\n{}\n}})();",
                            serde_json::json!(host),
                            style_script(&cosmetics.css),
                            cosmetics.script,
                        );
                        let (page, owner) = (start_page.clone(), web.clone());
                        let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, id| {
                            result?;
                            if page.generation.get() == generation {
                                page.script.replace(Some(id));
                                Ok(())
                            } else {
                                owner.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id))
                            }
                        }));
                        web.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &done)?;
                    }
                    start_page.cosmetics.replace(cosmetics);
                    Ok(())
                })),
                &mut token,
            )?;

            let (ready_page, ready_shields) = (page.clone(), shields.clone());
            self.web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
                    web.map_or(Ok(()), |web| hide_generic(&web, &ready_page, &ready_shields))
                })),
                &mut token,
            )?;
            let (late_page, late_shields) = (page.clone(), shields.clone());
            self.web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |web, _| {
                    web.map_or(Ok(()), |web| hide_generic(&web, &late_page, &late_shields))
                })),
                &mut token,
            )
        }
    }
}

/// Collects the classes and ids in use and hides those the lists name.
fn hide_generic(web: &ICoreWebView2, page: &Rc<Page>, shields: &Rc<Shields>) -> Result<()> {
    if !page.cosmetics.borrow().generic {
        return Ok(());
    }
    const COLLECT: PCWSTR = w!(
        "(()=>{const c=new Set,i=new Set;for(const e of document.querySelectorAll('[class],[id]')){\
         if(e.id)i.add(String(e.id));for(const n of e.classList)c.add(n)}return[[...c],[...i]]})()"
    );
    let (owner, page, shields) = (web.clone(), page.clone(), shields.clone());
    let generation = page.generation.get();
    let done = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
        result?;
        let Ok((classes, ids)) = serde_json::from_str::<(Vec<String>, Vec<String>)>(&json) else { return Ok(()) };
        if page.generation.get() != generation {
            return Ok(());
        }
        let css = shields.generic_css(&classes, &ids, &page.cosmetics.borrow().exceptions);
        if !css.is_empty() {
            let ignore = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
            unsafe { owner.ExecuteScript(&HSTRING::from(style_script(&css)), &ignore)? };
        }
        Ok(())
    }));
    unsafe { web.ExecuteScript(COLLECT, &done) }
}

fn style_script(css: &str) -> String {
    if css.is_empty() {
        return String::new();
    }
    format!(
        "{{const s=new CSSStyleSheet();s.replaceSync({});document.adoptedStyleSheets=[...document.adoptedStyleSheets,s];}}",
        serde_json::json!(css)
    )
}

fn respond(
    environment: &ICoreWebView2Environment,
    status: i32,
    headers: &str,
    body: &[u8],
) -> Result<ICoreWebView2WebResourceResponse> {
    let reason = match status {
        200 => w!("OK"),
        404 => w!("Not Found"),
        _ => w!("Blocked"),
    };
    unsafe {
        let stream = SHCreateMemStream(Some(body));
        environment.CreateWebResourceResponse(stream.as_ref(), status, reason, &HSTRING::from(headers))
    }
}

/// WebView2 resource kinds in the filter lists' vocabulary.
fn kind(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        _ => "other",
    }
}

fn shortcut(key: u32, control: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    use Shortcut::*;
    const PAGE_UP: u32 = 0x21;
    const PAGE_DOWN: u32 = 0x22;
    const F4: u32 = 0x73;
    let letter = char::from_u32(key).unwrap_or('\0');
    Some(match (control, shift, alt) {
        (true, false, false) => match (key, letter) {
            (0x09 | PAGE_DOWN, _) => NextTab,
            (PAGE_UP, _) => PreviousTab,
            (F4, _) => CloseTab,
            (0x74, _) => HardReload,
            (_, 'T') => NewTab,
            (_, 'W') => CloseTab,
            (_, 'L' | 'K') => Address,
            (_, 'R') => Reload,
            (_, 'H') => History,
            (_, 'J') => Downloads,
            (_, 'D') => Bookmark,
            (_, 'P') => Print,
            (_, '1'..='9') => Tab((key - u32::from(b'1')) as usize),
            _ => return None,
        },
        (true, true, false) => match (key, letter) {
            (0x09, _) => PreviousTab,
            (0x2E, _) => ClearData,
            (_, 'T') => Reopen,
            (_, 'N') => Incognito,
            (_, 'R') => HardReload,
            (_, 'B') => BookmarksBar,
            (_, 'I') => DevTools,
            (_, 'W') => Quit,
            _ => return None,
        },
        (false, false, true) => match (key, letter) {
            (0x25, _) => Back,
            (0x27, _) => Forward,
            (0x24, _) => Home,
            (F4, _) => Quit,
            (_, 'D') => Address,
            _ => return None,
        },
        (false, _, false) => match key {
            0x74 if shift => HardReload,
            0x74 => Reload,
            0x75 => Address,
            0x7A => Fullscreen,
            0x7B => DevTools,
            _ => return None,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_match_chrome() {
        assert_eq!(shortcut(u32::from(b'T'), true, false, false), Some(Shortcut::NewTab));
        assert_eq!(shortcut(u32::from(b'T'), true, true, false), Some(Shortcut::Reopen));
        assert_eq!(shortcut(u32::from(b'9'), true, false, false), Some(Shortcut::Tab(8)));
        assert_eq!(shortcut(0x09, true, true, false), Some(Shortcut::PreviousTab));
        // Typing and page shortcuts are left alone.
        assert_eq!(shortcut(u32::from(b'T'), false, false, false), None);
        assert_eq!(shortcut(u32::from(b'C'), true, false, false), None);
        assert_eq!(shortcut(u32::from(b'F'), true, false, false), None);
    }
}
