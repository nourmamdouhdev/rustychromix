//! The few Win32 pieces winit does not cover.

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CombineRgn, CreateFontW, CreateRectRgn, CreateRoundRectRgn,
            CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DeleteObject, DrawTextW, EndPaint,
            FW_SEMIBOLD, FillRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, RGN_OR, SelectObject, SetBkMode, SetTextColor, SetWindowRgn,
            TRANSPARENT, UpdateWindow,
        },
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MBUTTON, VK_MENU, VK_SHIFT},
            Shell::{DefSubclassProc, SetWindowSubclass, ShellExecuteW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};
use std::cell::{Cell, RefCell};

/// Hidden window through which a second start talks to the running browser.
const INBOX: PCWSTR = w!("RustychromixInbox");

type Receiver = Box<dyn Fn(String)>;

thread_local! {
    static RECEIVER: RefCell<Option<Receiver>> = const { RefCell::new(None) };
    static DARK: Cell<bool> = const { Cell::new(false) };
}

/// Lets the installer see that the browser is running. Windows frees it on exit.
pub fn mark_running() {
    let _ = unsafe { CreateMutexW(None, false, w!("RustychromixRunning")) };
}

/// Windows leaves the choice of the default browser to the user.
pub fn open_default_apps() {
    let page = w!("ms-settings:defaultapps?registeredAppUser=Rustychromix");
    unsafe { ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL) };
}

/// Covers the window with the logo while the engine starts.
pub fn create_splash(parent: HWND, width: i32, height: i32, dark: bool) -> Result<HWND> {
    unsafe extern "system" fn splash_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_PAINT => {
                unsafe { paint_splash(window) };
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
    }
    DARK.set(dark);
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(splash_proc),
            hInstance: instance,
            lpszClassName: w!("RustychromixSplash"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
        let (extra, name) = (WINDOW_EX_STYLE::default(), class.lpszClassName);
        CreateWindowExW(extra, name, None, style, 0, 0, width, height, Some(parent), None, Some(instance), None)
    }
}

unsafe fn paint_splash(window: HWND) {
    let (back, fore) =
        if DARK.get() { (COLORREF(0x242120), COLORREF(0xEDEAE8)) } else { (COLORREF(0xFFFFFF), COLORREF(0x1F1F1F)) };
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let canvas = BeginPaint(window, &mut paint);
        let mut area = RECT::default();
        let _ = GetClientRect(window, &mut area);
        let brush = CreateSolidBrush(back);
        FillRect(canvas, &area, brush);
        let _ = DeleteObject(brush.into());

        let px = |value: i32| value * GetDpiForWindow(window) as i32 / 96;
        let size = px(96);
        let (left, top) = ((area.right - size) / 2, (area.bottom - size) / 2 - px(24));
        // Resource 1 is the program icon.
        if let Ok(module) = GetModuleHandleW(None)
            && let Ok(icon) = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
        {
            let icon = HICON(icon.0);
            let _ = DrawIconEx(canvas, left, top, icon, size, size, 0, None, DI_NORMAL);
            let _ = DestroyIcon(icon);
        }
        let (weight, face) = (FW_SEMIBOLD.0 as i32, w!("Segoe UI"));
        let (precision, clip, quality) = (OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY);
        let font = CreateFontW(-px(24), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, precision, clip, quality, 0, face);
        let old = SelectObject(canvas, font.into());
        SetBkMode(canvas, TRANSPARENT);
        SetTextColor(canvas, fore);
        let mut line = RECT { top: top + size + px(16), ..area };
        let mut text: Vec<u16> = "Rustychromix".encode_utf16().collect();
        DrawTextW(canvas, &mut text, &mut line, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(canvas, old);
        let _ = DeleteObject(font.into());
        let _ = EndPaint(window, &paint);
    }
}

/// Keeps the splash above everything else in the window.
pub fn place_splash(splash: HWND, width: i32, height: i32) {
    unsafe {
        let _ = SetWindowPos(splash, Some(HWND_TOP), 0, 0, width, height, SWP_NOACTIVATE);
        let _ = UpdateWindow(splash);
    }
}

pub fn remove_splash(splash: HWND) {
    let _ = unsafe { DestroyWindow(splash) };
}

/// Hands `text` to the browser that owns the inbox `name`; false if there is none.
pub fn send_to_running(name: &str, text: &str) -> bool {
    unsafe {
        let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, INBOX, &HSTRING::from(name)) else { return false };
        // This process was started by the user, so it may pass the foreground on.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let data = COPYDATASTRUCT { dwData: 0, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
        let data = LPARAM(&raw const data as isize);
        SendMessageTimeoutW(window, WM_COPYDATA, WPARAM(0), data, SMTO_ABORTIFHUNG, 5000, None);
        true
    }
}

pub fn create_inbox(name: &str, receiver: impl Fn(String) + 'static) -> Result<HWND> {
    unsafe extern "system" fn inbox_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if message != WM_COPYDATA {
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        let bytes = unsafe {
            let data = &*(lparam.0 as *const COPYDATASTRUCT);
            if data.lpData.is_null() || data.cbData == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
            }
        };
        let text = String::from_utf8_lossy(bytes).into_owned();
        RECEIVER.with_borrow(|receiver| {
            if let Some(receiver) = receiver {
                receiver(text);
            }
        });
        LRESULT(1)
    }
    RECEIVER.set(Some(Box::new(receiver)));
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(inbox_proc),
            hInstance: instance,
            lpszClassName: INBOX,
            ..Default::default()
        };
        RegisterClassW(&class);
        let (style, name) = (WINDOW_EX_STYLE::default(), HSTRING::from(name));
        CreateWindowExW(style, INBOX, &name, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None)
    }
}

/// Removes the title bar but keeps the native frame, so resizing, snapping,
/// shadows and animations behave like in any other window.
pub fn remove_title_bar(window: HWND) {
    unsafe {
        let _ = SetWindowSubclass(window, Some(frame_proc), 1, 0);
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(window, None, 0, 0, 0, 0, flags);
    }
}

unsafe extern "system" fn frame_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        // Full screen windows have no caption and need no correction.
        if message != WM_NCCALCSIZE || wparam.0 == 0 || style & WS_CAPTION.0 != WS_CAPTION.0 {
            return DefSubclassProc(window, message, wparam, lparam);
        }
        let rect = lparam.0 as *mut RECT;
        let top = (*rect).top;
        let result = DefSubclassProc(window, message, wparam, lparam);
        (*rect).top = top;
        if IsZoomed(window).as_bool() {
            // A maximized window extends past the screen by the frame width.
            let dpi = GetDpiForWindow(window);
            (*rect).top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        }
        result
    }
}

/// Child window that hosts the browser UI above the pages.
pub fn create_host(parent: HWND) -> Result<HWND> {
    unsafe extern "system" fn host_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            hInstance: instance,
            lpszClassName: w!("RustychromixHost"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            None,
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            Some(instance),
            None,
        )
    }
}

/// Sizes the host and clips it to the toolbar plus the open popup, if any.
/// `bar` is the toolbar height; the popup is `(left, top, right, bottom, radius)`.
pub fn place_host(host: HWND, width: i32, bar: i32, popup: Option<(RECT, i32)>, visible: bool) -> i32 {
    let height = popup.map_or(bar, |(rect, _)| rect.bottom.max(bar));
    unsafe {
        let show = if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        let _ = SetWindowPos(host, Some(HWND_TOP), 0, 0, width, height, SWP_NOACTIVATE | show);
        let region = popup.map(|(rect, radius)| {
            let region = CreateRectRgn(0, 0, width, bar);
            let extra = CreateRoundRectRgn(rect.left, rect.top, rect.right + 1, rect.bottom + 1, radius * 2, radius * 2);
            CombineRgn(Some(region), Some(region), Some(extra), RGN_OR);
            let _ = DeleteObject(extra.into());
            region
        });
        // The window owns the region from here on.
        SetWindowRgn(host, region, true);
    }
    height
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

pub fn modifiers() -> (bool, bool, bool) {
    (is_down(VK_CONTROL), is_down(VK_SHIFT), is_down(VK_MENU))
}

/// Whether the middle button is down or was pressed since the last call.
pub fn middle_clicked() -> bool {
    unsafe { GetAsyncKeyState(i32::from(VK_MBUTTON.0)) != 0 }
}

/// Percentage of physical memory in use.
pub fn memory_load() -> u32 {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    match unsafe { GlobalMemoryStatusEx(&mut status) } {
        Ok(()) => status.dwMemoryLoad,
        Err(_) => 0,
    }
}
