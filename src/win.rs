//! Windows side: finding the game window, screen capture, mouse input,
//! global hotkey polling, the screen eyedropper and elevation.

#![allow(clippy::upper_case_acronyms)]

use crate::color::Rgb;
use crate::detect::{self, PaletteRect};
use crate::frame::Frame;
use crate::hotkey::Hotkey;
use crate::session::{CursorWatch, Event, Game, Outcome};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, GetPixel, MonitorFromPoint, ReleaseDC, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CAPTUREBLT, DIB_RGB_COLORS,
    HBITMAP, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, OpenProcessToken,
};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEINPUT, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_MENU, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IsIconic, IsWindow,
    MessageBoxW, PostThreadMessageW, SetCursorPos, SetForegroundWindow, SetWindowsHookExW,
    ShowWindow, UnhookWindowsHookEx, UpdateLayeredWindow, HC_ACTION, MB_ICONERROR, MB_OK, MSG,
    MSLLHOOKSTRUCT, SW_RESTORE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, ULW_ALPHA, WH_MOUSE_LL, WM_APP,
    WM_QUIT, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Physical-pixel coordinates everywhere (capture, cursor and clicks must agree).
pub fn init_dpi() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn show_error(text: &str) {
    let (t, c) = (wide(text), wide("Chromabi"));
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Starts a new elevated copy (UAC prompt). Returns false if the user declined.
pub fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe = wide(&exe.to_string_lossy());
    let verb = wide("runas");
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    r as isize > 32
}

/// Shows a folder in Explorer.
pub fn open_folder(dir: &std::path::Path) -> bool {
    let (verb, dir) = (wide("open"), wide(&dir.to_string_lossy()));
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            dir.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    r as isize > 32
}

fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Down now, or tapped since the last call. A quick tap can start and end
/// between two checks, so looking only at "down now" misses it.
fn key_pressed(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) != 0 }
}

/// Was Esc pressed since the last call?
pub fn esc_pressed() -> bool {
    key_pressed(VK_ESCAPE)
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Screen pixel under the cursor (for the eyedropper) and whether the left
/// button was pressed.
pub fn screen_pixel_at_cursor() -> (Rgb, bool) {
    let (x, y) = cursor_pos();
    let c = unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let c = GetPixel(dc, x, y);
        ReleaseDC(std::ptr::null_mut(), dc);
        c
    };
    let rgb = Rgb::new(c as u8, (c >> 8) as u8, (c >> 16) as u8);
    (rgb, key_pressed(VK_LBUTTON))
}

/// Waits (up to `timeout_ms`) until every key of the hotkey is released.
pub fn wait_keys_released(hotkey: Hotkey, timeout_ms: u64) {
    let mut waited = 0;
    while waited < timeout_ms
        && (key_down(hotkey.key as u16)
            || [VK_CONTROL, VK_SHIFT, VK_MENU].into_iter().any(key_down))
    {
        std::thread::sleep(Duration::from_millis(10));
        waited += 10;
    }
}

static HOTKEY: AtomicU32 = AtomicU32::new(0);

pub fn set_hotkey(hotkey: Option<Hotkey>) {
    HOTKEY.store(hotkey.map_or(0, Hotkey::to_bits), Ordering::Relaxed);
}

fn hotkey_down(h: Hotkey) -> bool {
    key_down(h.key as u16)
        && key_down(VK_CONTROL) == h.ctrl
        && key_down(VK_SHIFT) == h.shift
        && key_down(VK_MENU) == h.alt
}

pub fn held_hotkey() -> Option<Hotkey> {
    let key = crate::hotkey::keys().find(|k| key_down(*k as u16))?;
    Some(Hotkey {
        ctrl: key_down(VK_CONTROL),
        shift: key_down(VK_SHIFT),
        alt: key_down(VK_MENU),
        key,
    })
}

/// Calls `on_toggle` on every hotkey press, from a background thread, with the
/// window that was in front at that moment.
pub fn spawn_hotkey(on_toggle: impl Fn(isize) + Send + 'static) {
    std::thread::spawn(move || {
        let mut was = false;
        let mut watched = 0;
        loop {
            let bits = HOTKEY.load(Ordering::Relaxed);
            let now = bits != 0 && hotkey_down(Hotkey::from_bits(bits));
            if now && !was && bits == watched {
                on_toggle(unsafe { GetForegroundWindow() } as isize);
            }
            was = now;
            watched = bits;
            std::thread::sleep(Duration::from_millis(10));
        }
    });
}

#[derive(Clone, Copy)]
struct Hwnd(isize);
impl Hwnd {
    fn get(self) -> HWND {
        self.0 as HWND
    }
}

pub fn find_window(title: &str) -> Option<isize> {
    let t = wide(title);
    let h = unsafe { FindWindowW(std::ptr::null(), t.as_ptr()) };
    (!h.is_null()).then_some(h as isize)
}

/// May the hotkey start a search from this window? Only from the game or
/// Chromabi itself: other apps use the same keys too (Ctrl+Shift+S is Save As).
pub fn hotkey_window_ok(foreground: isize, title: &str) -> bool {
    foreground != 0 && (is_own_window(foreground) || find_window(title) == Some(foreground))
}

pub fn is_own_window(hwnd: isize) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd as HWND, &mut pid) };
    pid == std::process::id()
}

/// Client-area origin on screen (physical pixels).
pub fn client_origin(hwnd: isize) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        ClientToScreen(hwnd as HWND, &mut p);
    }
    (p.x, p.y)
}

/// Brings the game to the front (used when starting from Chromabi's button).
/// Windows only lets the foreground app hand over focus; if that's refused,
/// a tap of Alt (the standard workaround) grants the right, then retry.
pub fn focus_window(hwnd: isize) -> bool {
    let h = hwnd as HWND;
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        for attempt in 0..3 {
            if attempt > 0 {
                tap_alt();
            }
            SetForegroundWindow(h);
            std::thread::sleep(Duration::from_millis(150));
            if GetForegroundWindow() == h {
                return true;
            }
        }
        false
    }
}

fn tap_alt() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: CHROMABI_INPUT,
            },
        },
    };
    let inputs = [key(0), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

/// A top-down 32-bit bitmap and its pixels (BGRA), or null.
unsafe fn bitmap(dc: HDC, w: u32, h: u32) -> (HBITMAP, *mut core::ffi::c_void) {
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        (bmp, bits)
    }
}

/// Captures a rectangle of the screen (physical pixels).
fn grab(x: i32, y: i32, w: u32, h: u32) -> Result<Frame, String> {
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return Err("Screen capture failed (no desktop).".into());
        }
        let mem = CreateCompatibleDC(screen);
        let (bmp, bits) = bitmap(mem, w, h);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            return Err("Screen capture failed (bitmap).".into());
        }
        let old = SelectObject(mem, bmp);
        let ok = BitBlt(
            mem,
            0,
            0,
            w as i32,
            h as i32,
            screen,
            x,
            y,
            SRCCOPY | CAPTUREBLT,
        );
        let bytes = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        if ok == 0 {
            return Err("Screen capture failed.".into());
        }
        Ok(Frame::from_bgra_bytes(w, h, &bytes))
    }
}

/// Tag on Chromabi's own synthetic mouse input, so the mouse lock lets it
/// through while swallowing the real mouse.
const CHROMABI_INPUT: usize = 0x4348_524D; // "CHRM"

fn send_button(flags: u32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: CHROMABI_INPUT,
            },
        },
    };
    unsafe {
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
}

/// While a run is going, ignores the physical mouse (moves, clicks, wheel) so
/// it can't knock the aim off. Chromabi's own input passes. The keyboard is
/// untouched, so the hotkey and Esc still stop the run. Released when
/// dropped, and by Windows if Chromabi exits.
pub struct MouseLock {
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
}

static MOUSE_LOCKED: AtomicBool = AtomicBool::new(false);
static SET_X: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(i32::MIN);
static SET_Y: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(i32::MIN);

unsafe extern "system" fn mouse_lock_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && MOUSE_LOCKED.load(Ordering::Relaxed) {
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let ours = info.dwExtraInfo == CHROMABI_INPUT
            || (info.pt.x == SET_X.load(Ordering::Relaxed)
                && info.pt.y == SET_Y.load(Ordering::Relaxed));
        if !ours {
            return 1; // swallow
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

impl MouseLock {
    pub fn start() -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            let hook = SetWindowsHookExW(
                WH_MOUSE_LL,
                Some(mouse_lock_proc),
                GetModuleHandleW(std::ptr::null()),
                0,
            );
            let _ = tx.send((tid, !hook.is_null()));
            if hook.is_null() {
                return;
            }
            MOUSE_LOCKED.store(true, Ordering::Relaxed);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            MOUSE_LOCKED.store(false, Ordering::Relaxed);
            UnhookWindowsHookEx(hook);
        });
        match rx.recv() {
            Ok((thread_id, true)) => Some(Self {
                thread_id,
                thread: Some(thread),
            }),
            _ => {
                let _ = thread.join();
                None
            }
        }
    }
}

impl Drop for MouseLock {
    fn drop(&mut self) {
        MOUSE_LOCKED.store(false, Ordering::Relaxed);
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A small picture floating above everything: ignores the mouse and never
/// takes focus from the game. Closed when dropped.
struct FloatingPicture {
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
    pictures: std::sync::mpsc::Sender<(POINT, image::RgbaImage)>,
}

/// Thread message: a new picture is waiting in the channel.
const WM_NEW_PICTURE: u32 = WM_APP + 1;

impl FloatingPicture {
    fn start(title: &'static str) -> Option<Self> {
        let (pictures, waiting) = std::sync::mpsc::channel::<(POINT, image::RgbaImage)>();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                wide("STATIC").as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            let _ = tx.send((!hwnd.is_null()).then(|| GetCurrentThreadId()));
            if hwnd.is_null() {
                return;
            }
            let mut shown = false;
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.hwnd.is_null() && msg.message == WM_NEW_PICTURE {
                    // Only the newest matters if several piled up.
                    if let Some((at, picture)) = waiting.try_iter().last() {
                        if paint_layered(hwnd, at, &picture) && !shown {
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            shown = true;
                        }
                    }
                } else {
                    DispatchMessageW(&msg);
                }
            }
            DestroyWindow(hwnd);
        });
        match rx.recv() {
            Ok(Some(thread_id)) => Some(Self {
                thread_id,
                thread: Some(thread),
                pictures,
            }),
            _ => {
                let _ = thread.join();
                None
            }
        }
    }

    fn show(&self, at: (i32, i32), picture: image::RgbaImage) {
        let _ = self.pictures.send((POINT { x: at.0, y: at.1 }, picture));
        unsafe {
            PostThreadMessageW(self.thread_id, WM_NEW_PICTURE, 0, 0);
        }
    }
}

impl Drop for FloatingPicture {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The monitor at a screen position: its bounds (left, top, right, bottom).
fn monitor_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info);
        let m = info.rcMonitor;
        (m.left, m.top, m.right, m.bottom)
    }
}

/// The "how to stop" overlay beside the Dyeing Form (see [`crate::overlay`]).
struct StopOverlay {
    window: FloatingPicture,
    picture: image::RgbaImage,
    /// Palette position (screen) it was last placed for.
    placed_for: Option<(i32, i32)>,
}

impl StopOverlay {
    fn start(dpi: u32, hotkey: Hotkey) -> Option<Self> {
        Some(Self {
            window: FloatingPicture::start("Chromabi overlay")?,
            picture: crate::overlay::image(dpi, hotkey == Hotkey::default()),
            placed_for: None,
        })
    }

    /// Moves beside the form whose palette is at this screen position.
    /// Returns the new position if it moved.
    fn follow(&mut self, palette: (i32, i32)) -> Option<(i32, i32)> {
        if self.placed_for == Some(palette) {
            return None;
        }
        self.placed_for = Some(palette);
        let size = (self.picture.width() as i32, self.picture.height() as i32);
        let at = crate::overlay::place(palette, size, monitor_at(palette.0, palette.1))?;
        self.window.show(at, self.picture.clone());
        Some(at)
    }
}

/// The eyedropper's magnifier: enlarged pixels above the mouse, with the one
/// that would be taken outlined. Closed when dropped.
pub struct Magnifier {
    window: FloatingPicture,
    zoom: u32,
}

impl Magnifier {
    /// `scale` is the display scale (1.0 = 100%).
    pub fn start(scale: f32) -> Option<Self> {
        Some(Self {
            window: FloatingPicture::start("Chromabi magnifier")?,
            zoom: (crate::overlay::ZOOM as f32 * scale).round().max(1.) as u32,
        })
    }

    /// Follows the mouse.
    pub fn update(&self) {
        use crate::overlay::{magnified, place_magnifier, PIXELS};
        let (x, y) = cursor_pos();
        let half = PIXELS as i32 / 2;
        if let Ok(f) = grab(x - half, y - half, PIXELS, PIXELS) {
            let picture = magnified(&f, self.zoom);
            let size = (picture.width() as i32, picture.height() as i32);
            let at = place_magnifier((x, y), size, monitor_at(x, y));
            self.window.show(at, picture);
        }
    }
}

/// Puts a picture with see-through pixels into a layered window at `at`.
unsafe fn paint_layered(hwnd: HWND, at: POINT, picture: &image::RgbaImage) -> bool {
    let (w, h) = picture.dimensions();
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let (bmp, bits) = bitmap(dc, w, h);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return false;
        }
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (o, p) in out.chunks_exact_mut(4).zip(picture.pixels()) {
            // Windows wants BGRA with the color already multiplied by alpha.
            let [r, g, b, a] = p.0;
            let mul = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
            o.copy_from_slice(&[mul(b), mul(g), mul(r), a]);
        }
        let old = SelectObject(dc, bmp);
        let size = SIZE {
            cx: w as i32,
            cy: h as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            hwnd,
            std::ptr::null_mut(),
            &at,
            &size,
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ok != 0
    }
}

/// The real game, driven through screen capture and mouse input.
pub struct WinGame {
    hwnd: Hwnd,
    /// Capture rectangle relative to the client area (around the Dyeing Form).
    region: Option<RECT>,
    client_origin: (i32, i32),
    /// Cursor position at the last check (screen). The game itself moves the
    /// cursor once on some form changes, so only a cursor that keeps moving
    /// across several checks counts as the user taking the mouse.
    cursor: CursorWatch,
    mouse_lock: Option<MouseLock>,
    overlay: Option<StopOverlay>,
    pub click_hold_ms: u64,
    log: RunLog,
    stop: Arc<AtomicBool>,
    on_event: Box<dyn FnMut(&Event) + Send>,
}

impl WinGame {
    pub fn new(
        hwnd: isize,
        click_hold_ms: u64,
        stop: Arc<AtomicBool>,
        on_event: Box<dyn FnMut(&Event) + Send>,
    ) -> Self {
        Self {
            hwnd: Hwnd(hwnd),
            region: None,
            client_origin: (0, 0),
            cursor: CursorWatch::default(),
            mouse_lock: None,
            overlay: None,
            click_hold_ms,
            log: RunLog::off(),
            stop,
            on_event,
        }
    }

    /// Ignores the physical mouse for this run (see [`MouseLock`]).
    pub fn with_mouse_lock(mut self) -> Self {
        self.mouse_lock = MouseLock::start();
        let state = if self.mouse_lock.is_some() {
            "mouse locked for this run"
        } else {
            "couldn't lock the mouse; moving it stops the run"
        };
        self.log.line(state.into());
        self
    }

    /// Shows how to stop beside the Dyeing Form for this run.
    pub fn with_stop_overlay(mut self, hotkey: Hotkey) -> Self {
        self.overlay = StopOverlay::start(unsafe { GetDpiForWindow(self.hwnd.get()) }, hotkey);
        if self.overlay.is_none() {
            self.log.line("couldn't show the overlay".into());
        }
        self
    }

    /// Keeps the overlay beside the form; `palette` is relative to the region.
    fn place_overlay(&mut self, palette: PaletteRect) {
        let at = self.to_screen(palette.x as i32, palette.y as i32);
        if let Some(p) = self.overlay.as_mut().and_then(|o| o.follow(at)) {
            self.log.line(format!("overlay at {p:?}"));
        }
    }

    /// Records this run in `last-run.log` (auto-find runs only, so a one-off
    /// capture doesn't wipe the last run's log).
    pub fn with_run_log(mut self) -> Self {
        self.log = RunLog::create();
        self
    }

    fn client(&mut self) -> Result<(i32, i32, u32, u32), String> {
        let h = self.hwnd.get();
        unsafe {
            if IsWindow(h) == 0 {
                return Err("The game window closed.".into());
            }
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetClientRect(h, &mut r);
            let mut p = POINT { x: 0, y: 0 };
            ClientToScreen(h, &mut p);
            self.client_origin = (p.x, p.y);
            Ok((
                p.x,
                p.y,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            ))
        }
    }

    fn to_screen(&self, x: i32, y: i32) -> (i32, i32) {
        let (rx, ry) = self.region.map_or((0, 0), |r| (r.left, r.top));
        (self.client_origin.0 + rx + x, self.client_origin.1 + ry + y)
    }
}

impl Game for WinGame {
    fn capture(&mut self) -> Result<Frame, String> {
        let (cx, cy, cw, ch) = self.client()?;
        if cw == 0 || ch == 0 {
            return Err("The game window is minimized.".into());
        }
        if let Some(r) = self.region {
            let f = grab(
                cx + r.left,
                cy + r.top,
                (r.right - r.left) as u32,
                (r.bottom - r.top) as u32,
            )?;
            if let Some(p) = detect::find_palette(&f) {
                self.place_overlay(p);
                return Ok(f);
            }
            self.region = None; // window or form moved; search the whole client
        }
        let full = grab(cx, cy, cw, ch)?;
        let Some(p) = detect::find_palette(&full) else {
            return Ok(full);
        };
        let r = RECT {
            left: (p.x as i32 - 160).max(0),
            top: (p.y as i32 - 110).max(0),
            right: (p.x as i32 + 310).min(cw as i32),
            bottom: (p.y as i32 + 510).min(ch as i32),
        };
        self.region = Some(r);
        self.place_overlay(PaletteRect {
            x: p.x - r.left as u32,
            y: p.y - r.top as u32,
        });
        let mut px = Vec::with_capacity(((r.right - r.left) * (r.bottom - r.top)) as usize);
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                px.push(full.get(x as u32, y as u32));
            }
        }
        Ok(Frame::new(
            (r.right - r.left) as u32,
            (r.bottom - r.top) as u32,
            px,
        ))
    }

    fn move_mouse(&mut self, x: i32, y: i32) {
        let (sx, sy) = self.to_screen(x, y);
        SET_X.store(sx, Ordering::Relaxed);
        SET_Y.store(sy, Ordering::Relaxed);
        unsafe {
            SetCursorPos(sx, sy);
        }
        self.cursor.moved_to((sx, sy));
        self.log.line(format!("move ({x},{y}) screen ({sx},{sy})"));
    }

    fn click(&mut self, x: i32, y: i32) {
        self.move_mouse(x, y);
        self.log.line(format!("click ({x},{y})"));
        std::thread::sleep(Duration::from_millis(self.click_hold_ms.max(10)));
        send_button(MOUSEEVENTF_LEFTDOWN);
        std::thread::sleep(Duration::from_millis(self.click_hold_ms.max(10)));
        send_button(MOUSEEVENTF_LEFTUP);
        std::thread::sleep(Duration::from_millis(10));
    }

    fn sleep_ms(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    fn check_abort(&mut self) -> Option<String> {
        let reason = self.abort_reason();
        if let Some(r) = &reason {
            self.log.line(format!("stop: {r}"));
        }
        reason
    }

    fn report(&mut self, event: &Event) {
        self.log.line(format!("{event:?}"));
        (self.on_event)(event);
    }

    fn note(&mut self, msg: &str) {
        self.log.line(msg.to_string());
    }

    fn finished(&mut self, out: &Outcome) {
        self.log.line(format!("outcome: {out:?}"));
        if !matches!(out, Outcome::Found { .. }) {
            // What the form looked like when the run ended, for diagnosis.
            if let Ok(f) = self.capture() {
                let path = RunLog::dir().join("last-run.png");
                let img = image::RgbImage::from_raw(f.width, f.height, f.to_rgb_bytes());
                if let Some(img) = img {
                    let _ = img.save(&path);
                }
            }
        }
    }
}

impl WinGame {
    fn abort_reason(&mut self) -> Option<String> {
        if self.stop.load(Ordering::Relaxed) {
            return Some("Stopped.".into());
        }
        if esc_pressed() {
            return Some("Stopped (Esc).".into());
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg != self.hwnd.get() {
            self.log.line(format!(
                "foreground is {:?}, game is {:?}",
                fg,
                self.hwnd.get()
            ));
            return Some("Stopped because the game isn't the active window.".into());
        }
        let now = cursor_pos();
        let (jump, user) = self.cursor.observe(now);
        if let Some(j) = jump {
            self.log
                .line(format!("cursor moved {j}px to {now:?} without Chromabi"));
        }
        if user && self.mouse_lock.is_none() {
            return Some("Stopped because you moved the mouse.".into());
        }
        None
    }
}

/// `last-run.log`, next to the saved data: what the last run did, step by step, so
/// a run that stops early can be diagnosed. Overwritten by each run.
struct RunLog {
    file: Option<std::fs::File>,
    t0: std::time::Instant,
}

impl RunLog {
    fn dir() -> std::path::PathBuf {
        crate::store::default_path()
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default()
    }

    fn off() -> Self {
        Self {
            file: None,
            t0: std::time::Instant::now(),
        }
    }

    fn create() -> Self {
        let dir = Self::dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::remove_file(dir.join("last-run.png"));
        let mut log = Self {
            file: std::fs::File::create(dir.join("last-run.log")).ok(),
            t0: std::time::Instant::now(),
        };
        log.line(format!("Chromabi {}", env!("CARGO_PKG_VERSION")));
        log
    }

    fn line(&mut self, s: String) {
        use std::io::Write;
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{:>8.3} {s}", self.t0.elapsed().as_secs_f64());
        }
    }
}

/// Native "Open file" dialog for a file in madye's personal folder.
pub fn pick_ini_file() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> =
        "madye data (favorites.ini, history.db)\0favorites.ini;history.db\0All files\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title = wide("Choose a file in madye's personal folder");
    let mut buf = vec![0u16; 1024];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]).into())
}
