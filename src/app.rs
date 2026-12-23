//! The Windows half: finds the windows, moves them, puts everything back.
use gravity::physics::{max_share, Area, Body, Mode, Pull, World, MODES};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const STRENGTH: f32 = 2600.0;

const HK_TOGGLE: i32 = 1;
const HK_KICK: i32 = 2;
const HK_DOWN: i32 = 3;
const HK_UP: i32 = 4;
const HK_LEFT: i32 = 5;
const HK_RIGHT: i32 = 6;
const HK_QUIT: i32 = 7;
const HK_NEXT: i32 = 8;
const HK_PREVIOUS: i32 = 9;
/// The menu picks a mode directly: this one and the four after it.
const PICK_MODE: i32 = 20;

const WM_TRAY: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;

/// How a window looked before we touched it.
#[derive(Clone, Copy)]
struct Original {
    hwnd: isize,
    rect: RECT,
    maximized: bool,
    placement: WINDOWPLACEMENT,
}
unsafe impl Send for Original {}

/// Global so the panic hook can still put everything back.
static ORIGINALS: Mutex<Vec<Original>> = Mutex::new(Vec::new());

/// A falling window. Its body lives at the same index in the world.
struct Faller {
    hwnd: HWND,
    /// Invisible resize border around the visible frame: left, top, right, bottom.
    border: [i32; 4],
    /// Where we last put the window.
    placed: (i32, i32),
    /// Position at the previous frame while the user drags it.
    grabbed_at: Option<(i32, i32)>,
    refused: u8,
}

struct App {
    window: HWND,
    /// The shortcut that starts and stops, as written in the menu.
    toggle_key: &'static str,
    active: bool,
    world: World,
    fallers: Vec<Faller>,
    last_frame: Instant,
    last_scan: Instant,
    seed: u32,
    french: bool,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn run() {
    let start_now = std::env::args().any(|a| a == "--now");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let name = wide("BOX2-Gravity-single-instance");
        CreateMutexW(null(), 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        std::panic::set_hook(Box::new(|_| put_everything_back()));

        let instance = GetModuleHandleW(null());
        let class = wide("BOX2Gravity");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Never shown: it only receives hotkeys and tray clicks.
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP,
            0, 0, 0, 0, null_mut(), null_mut(), instance, null(),
        );

        let french = GetUserDefaultUILanguage() & 0x3ff == 0x0c;
        let mods = MOD_CONTROL | MOD_ALT;
        // On many keyboards Ctrl+Alt is also the key that types @ or ]. We never take those.
        let toggle_key = if !types_something('G' as u32) && RegisterHotKey(window, HK_TOGGLE, mods | MOD_NOREPEAT, 'G' as u32) != 0 {
            "Ctrl+Alt+G"
        } else if RegisterHotKey(window, HK_TOGGLE, mods | MOD_NOREPEAT, VK_HOME as u32) != 0 {
            if french { "Ctrl+Alt+Début" } else { "Ctrl+Alt+Home" }
        } else {
            ""
        };
        let now = Instant::now();
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                window, toggle_key, active: false, world: World::new(STRENGTH), fallers: Vec::new(),
                last_frame: now, last_scan: now, seed: clock_seed(), french,
            })
        });

        RegisterHotKey(window, HK_KICK, mods | MOD_NOREPEAT, VK_SPACE as u32);
        RegisterHotKey(window, HK_DOWN, mods, VK_DOWN as u32);
        RegisterHotKey(window, HK_UP, mods, VK_UP as u32);
        RegisterHotKey(window, HK_LEFT, mods, VK_LEFT as u32);
        RegisterHotKey(window, HK_RIGHT, mods, VK_RIGHT as u32);
        RegisterHotKey(window, HK_NEXT, mods, VK_NEXT as u32);
        RegisterHotKey(window, HK_PREVIOUS, mods, VK_PRIOR as u32);
        RegisterHotKey(window, HK_QUIT, mods | MOD_NOREPEAT, VK_END as u32);

        add_tray_icon(window, french, toggle_key);
        if start_now {
            with_app(App::start);
        }
        message_loop();

        put_everything_back();
        let mut icon = tray_data(window);
        Shell_NotifyIconW(NIM_DELETE, &mut icon);
    }
}

/// Does Ctrl+Alt with this key write a character on the user's keyboard?
unsafe fn types_something(key: u32) -> bool {
    let mut state = [0u8; 256];
    state[VK_CONTROL as usize] = 0x80;
    state[VK_MENU as usize] = 0x80;
    let mut out = [0u16; 8];
    let layout = GetKeyboardLayout(0);
    // 4: only ask, without changing the keyboard's state.
    let count = ToUnicodeEx(key, MapVirtualKeyExW(key, MAPVK_VK_TO_VSC, layout), state.as_ptr(), out.as_mut_ptr(), 8, 4, layout);
    count != 0 && (count < 0 || out[0] >= 32)
}

fn mode_name(mode: Mode, french: bool) -> &'static str {
    match (mode, french) {
        (Mode::Gravity, true) => "Gravité : elles tombent",
        (Mode::Gravity, false) => "Gravity: they fall",
        (Mode::Corner, true) => "Coin parfait : elles rebondissent",
        (Mode::Corner, false) => "Corner: they bounce around",
        (Mode::Shy, true) => "Timides : elles fuient la souris",
        (Mode::Shy, false) => "Shy: they run from the mouse",
        (Mode::Ducklings, true) => "Canetons : elles te suivent",
        (Mode::Ducklings, false) => "Ducklings: they follow you",
        (Mode::Hole, true) => "Trou noir : elles te tournent autour",
        (Mode::Hole, false) => "Black hole: they orbit you",
    }
}

fn clock_seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() | 1)
}

unsafe fn message_loop() {
    let mut msg: MSG = zeroed();
    loop {
        if with_app(|a| a.active).unwrap_or(false) {
            // Sleep a frame, but wake up as soon as a message arrives.
            MsgWaitForMultipleObjects(0, null(), 0, 8, QS_ALLINPUT);
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&msg);
            }
            with_app(App::frame);
        } else {
            // Idle: no CPU used at all.
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                return;
            }
            DispatchMessageW(&msg);
        }
    }
}

impl App {
    fn start(&mut self) {
        if self.active {
            return;
        }
        self.active = true;
        self.world.pull = Pull::Down;
        self.look_at_mouse();
        self.last_frame = Instant::now();
        self.scan();
        unsafe { timeBeginPeriod(1) };
    }

    fn stop(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        self.fallers.clear();
        self.world.bodies.clear();
        glide_back();
        put_everything_back();
        unsafe { timeEndPeriod(1) };
    }

    fn toggle(&mut self) {
        if self.active { self.stop() } else { self.start() }
    }

    fn kick(&mut self) {
        let mut seed = self.seed;
        self.world.kick(|| {
            // xorshift: plenty random for throwing windows around
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        });
        self.seed = seed;
    }

    fn pull(&mut self, pull: Pull) {
        self.start();
        if self.world.mode != Mode::Gravity {
            self.set_mode(Mode::Gravity);
        }
        self.world.set_pull(pull);
    }

    fn set_mode(&mut self, mode: Mode) {
        self.start();
        self.world.set_mode(mode);
        self.world.pull = Pull::Down;
        self.say("", mode_name(mode, self.french));
    }

    fn look_at_mouse(&mut self) {
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } != 0 {
            self.world.pointer = (p.x as f32, p.y as f32);
        }
    }

    /// Changes the icon's tooltip, and shows a notification when there is a title.
    fn say(&self, title: &str, text: &str) {
        unsafe {
            let mut d = tray_data(self.window);
            d.uFlags = NIF_TIP;
            copy_into(&mut d.szTip, text);
            if !title.is_empty() {
                d.uFlags |= NIF_INFO;
                d.dwInfoFlags = NIIF_NOSOUND;
                copy_into(&mut d.szInfoTitle, title);
                copy_into(&mut d.szInfo, text);
            }
            Shell_NotifyIconW(NIM_MODIFY, &mut d);
        }
    }

    /// Picks up windows that are not falling yet, including new ones.
    fn scan(&mut self) {
        self.last_scan = Instant::now();
        let mut found: Vec<HWND> = Vec::new();
        unsafe { EnumWindows(Some(collect), &mut found as *mut _ as LPARAM) };
        let share = max_share(found.len());
        for hwnd in found {
            if !self.fallers.iter().any(|f| f.hwnd == hwnd) {
                unsafe { self.add(hwnd, share) };
            }
        }
    }

    unsafe fn add(&mut self, hwnd: HWND, share: f32) {
        let Some((area, _)) = monitor_of(hwnd) else { return };
        let mut originals = ORIGINALS.lock().unwrap_or_else(|e| e.into_inner());
        if !originals.iter().any(|o| o.hwnd == hwnd as isize) {
            let mut o = Original {
                hwnd: hwnd as isize, rect: zeroed(), maximized: IsZoomed(hwnd) != 0, placement: zeroed(),
            };
            o.placement.length = size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowRect(hwnd, &mut o.rect) == 0 || GetWindowPlacement(hwnd, &mut o.placement) == 0 {
                return;
            }
            originals.push(o);
        }
        drop(originals);

        if IsZoomed(hwnd) != 0 {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let border = border_of(hwnd);
        let mut r: RECT = zeroed();
        GetWindowRect(hwnd, &mut r);
        let (max_w, max_h) = (
            ((area.right - area.left) * share) as i32 + border[0] + border[2],
            ((area.bottom - area.top) * share) as i32 + border[1] + border[3],
        );
        let resizable = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME != 0;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if resizable && (w > max_w || h > max_h) {
            // Shrink around the center so it doesn't jump.
            let (nw, nh) = (w.min(max_w), h.min(max_h));
            SetWindowPos(
                hwnd, null_mut(), r.left + (w - nw) / 2, r.top + (h - nh) / 2, nw, nh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            GetWindowRect(hwnd, &mut r); // some apps have a minimum size
        }
        self.fallers.push(Faller {
            hwnd, border, placed: (r.left, r.top), grabbed_at: None, refused: 0,
        });
        self.world.bodies.push(Body::new(
            (r.left + border[0]) as f32,
            (r.top + border[1]) as f32,
            (r.right - r.left - border[0] - border[2]) as f32,
            (r.bottom - r.top - border[1] - border[3]) as f32,
            area,
        ));
    }

    fn frame(&mut self) {
        if !self.active {
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        if dt < 0.004 {
            return;
        }
        self.last_frame = now;
        if now - self.last_scan > Duration::from_secs(1) {
            self.scan();
        }

        let dragged = dragged_window();
        let mut i = 0;
        while i < self.fallers.len() {
            if unsafe { self.sync(i, dragged, dt) } {
                i += 1;
            } else {
                self.fallers.remove(i);
                self.world.bodies.remove(i);
            }
        }
        self.look_at_mouse();
        let corners = self.world.corners;
        self.world.advance(dt);
        if self.world.corners > corners {
            let n = self.world.corners;
            let (title, text) = match (self.french, n) {
                (true, 1) => ("EN PLEIN DANS LE COIN !", "Tu l'as vu en vrai. Raconte-le à tes enfants.".to_string()),
                (false, 1) => ("RIGHT IN THE CORNER!", "You saw it happen. Tell your children.".to_string()),
                (true, _) => ("EN PLEIN DANS LE COIN !", format!("Ça fait {n}. Tu ne devais pas travailler ?")),
                (false, _) => ("RIGHT IN THE CORNER!", format!("That makes {n}. Weren't you supposed to be working?")),
            };
            self.say(title, &text);
        }

        for (f, b) in self.fallers.iter_mut().zip(&self.world.bodies) {
            let target = (b.x.round() as i32 - f.border[0], b.y.round() as i32 - f.border[1]);
            if b.held || target == f.placed {
                continue;
            }
            // Async, so an app that hangs can't freeze us.
            let ok = unsafe {
                SetWindowPos(
                    f.hwnd, null_mut(), target.0, target.1, 0, 0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                )
            };
            if ok != 0 {
                f.placed = target;
                f.refused = 0;
            } else {
                f.refused = f.refused.saturating_add(1);
            }
        }
    }

    /// Reads what happened to a window since last frame. False: stop tracking it.
    unsafe fn sync(&mut self, i: usize, dragged: HWND, dt: f32) -> bool {
        let f = &mut self.fallers[i];
        let b = &mut self.world.bodies[i];
        // Closed, minimized, maximized by the user, or run as administrator.
        if IsWindow(f.hwnd) == 0 || IsWindowVisible(f.hwnd) == 0 || IsIconic(f.hwnd) != 0
            || IsZoomed(f.hwnd) != 0 || f.refused > 3
        {
            return false;
        }
        let mut r: RECT = zeroed();
        if GetWindowRect(f.hwnd, &mut r) == 0 {
            return false;
        }
        b.w = (r.right - r.left - f.border[0] - f.border[2]).max(1) as f32;
        b.h = (r.bottom - r.top - f.border[1] - f.border[3]).max(1) as f32;

        if f.hwnd == dragged {
            let (px, py) = f.grabbed_at.unwrap_or((r.left, r.top));
            // Smoothed hand speed: this is what makes throwing feel right.
            b.vx = b.vx * 0.7 + (r.left - px) as f32 / dt * 0.3;
            b.vy = b.vy * 0.7 + (r.top - py) as f32 / dt * 0.3;
            if !b.held {
                (b.vx, b.vy) = (0.0, 0.0);
            }
            b.held = true;
            b.x = (r.left + f.border[0]) as f32;
            b.y = (r.top + f.border[1]) as f32;
            f.grabbed_at = Some((r.left, r.top));
            f.placed = (r.left, r.top);
        } else if b.held {
            b.held = false;
            f.grabbed_at = None;
            if let Some((area, _)) = monitor_of(f.hwnd) {
                b.area = area; // dropped on another screen
            }
        }
        true
    }
}

/// The window being moved with the mouse right now, if any.
fn dragged_window() -> HWND {
    unsafe {
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(0, &mut info) != 0 && info.flags & GUI_INMOVESIZE != 0 {
            return if info.hwndMoveSize.is_null() { info.hwndActive } else { info.hwndMoveSize };
        }
    }
    null_mut()
}

unsafe fn monitor_of(hwnd: HWND) -> Option<(Area, RECT)> {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
        return None;
    }
    let w = info.rcWork;
    let area = Area {
        left: w.left as f32, top: w.top as f32, right: w.right as f32, bottom: w.bottom as f32,
    };
    Some((area, info.rcMonitor))
}

/// Windows 10/11 windows are a few pixels bigger than they look.
unsafe fn border_of(hwnd: HWND) -> [i32; 4] {
    let (mut outer, mut seen): (RECT, RECT) = (zeroed(), zeroed());
    GetWindowRect(hwnd, &mut outer);
    let ok = DwmGetWindowAttribute(
        hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut seen as *mut _ as *mut c_void, size_of::<RECT>() as u32,
    ) == 0;
    if !ok || seen.right <= seen.left {
        return [0; 4];
    }
    [seen.left - outer.left, seen.top - outer.top, outer.right - seen.right, outer.bottom - seen.bottom]
        .map(|v| v.clamp(0, 40))
}

unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
    if can_fall(hwnd) {
        (*(out as *mut Vec<HWND>)).push(hwnd);
    }
    TRUE
}

unsafe fn can_fall(hwnd: HWND) -> bool {
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || IsHungAppWindow(hwnd) != 0 {
        return false;
    }
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if style & WS_CHILD != 0 || ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == GetCurrentProcessId() {
        return false;
    }
    // Suspended store apps and windows on other virtual desktops.
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut c_void, 4);
    if cloaked != 0 {
        return false;
    }
    let mut name = [0u16; 64];
    let len = GetClassNameW(hwnd, name.as_mut_ptr(), 64).max(0) as usize;
    let name = String::from_utf16_lossy(&name[..len]);
    if ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&name.as_str()) {
        return false;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(hwnd, &mut r);
    if r.right - r.left < 60 || r.bottom - r.top < 40 {
        return false;
    }
    // Leave full screen games and videos alone.
    if let Some((_, m)) = monitor_of(hwnd) {
        let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        if covers && IsZoomed(hwnd) == 0 {
            return false;
        }
    }
    true
}

/// Short animation from the pile back to where everything was.
fn glide_back() {
    let originals = ORIGINALS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut moves = Vec::new();
    for o in originals.iter().filter(|o| !o.maximized) {
        let hwnd = o.hwnd as HWND;
        unsafe {
            let mut r: RECT = zeroed();
            if IsIconic(hwnd) == 0 && IsZoomed(hwnd) == 0 && GetWindowRect(hwnd, &mut r) != 0 {
                moves.push((hwnd, r, o.rect));
            }
        }
    }
    let start = Instant::now();
    loop {
        let t = (start.elapsed().as_secs_f32() / 0.35).min(1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let mix = |a: i32, b: i32| a + ((b - a) as f32 * ease).round() as i32;
        for (hwnd, from, to) in &moves {
            unsafe {
                SetWindowPos(
                    *hwnd, null_mut(), mix(from.left, to.left), mix(from.top, to.top), 0, 0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
            }
        }
        if t >= 1.0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn put_everything_back() {
    // try_lock: this also runs from the panic hook.
    let originals = match ORIGINALS.try_lock() {
        Ok(mut o) => std::mem::take(&mut *o),
        Err(std::sync::TryLockError::Poisoned(e)) => std::mem::take(&mut *e.into_inner()),
        Err(_) => return,
    };
    for o in originals {
        let hwnd = o.hwnd as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 {
                continue;
            }
            if o.maximized {
                SetWindowPlacement(hwnd, &o.placement);
                if IsZoomed(hwnd) == 0 {
                    ShowWindowAsync(hwnd, SW_SHOWMAXIMIZED);
                }
            } else if IsZoomed(hwnd) == 0 {
                let r = o.rect;
                SetWindowPos(
                    hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
            }
        }
    }
}

unsafe fn tray_data(window: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = zeroed();
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = window;
    d.uID = TRAY_ID;
    d
}

fn copy_into(dst: &mut [u16], s: &str) {
    let last = dst.len() - 1;
    for (d, c) in dst[..last].iter_mut().zip(s.encode_utf16()) {
        *d = c;
    }
}

unsafe fn add_tray_icon(window: HWND, french: bool, key: &str) {
    let mut d = tray_data(window);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_INFO;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as *const u16);
    copy_into(&mut d.szTip, &format!("Gravity {key}"));
    let (title, text) = match (french, key) {
        (true, "") => ("Gravity est prêt", "Double-clique sur cette icône : tout tombe. Clic droit pour les autres bêtises.".to_string()),
        (false, "") => ("Gravity is ready", "Double-click this icon: everything falls. Right-click for the other modes.".to_string()),
        (true, _) => ("Gravity est prêt", format!("{key} : tout tombe, puis tout revient. Ctrl+Alt+Page suivante : une autre bêtise.")),
        (false, _) => ("Gravity is ready", format!("{key}: everything falls, then goes back. Ctrl+Alt+Page Down: another silly mode.")),
    };
    copy_into(&mut d.szInfoTitle, title);
    copy_into(&mut d.szInfo, &text);
    Shell_NotifyIconW(NIM_ADD, &mut d);
}

unsafe fn tray_menu(window: HWND) {
    let Some((active, french, key, mode)) = with_app(|a| (a.active, a.french, a.toggle_key, a.world.mode)) else { return };
    let add = |menu: HMENU, id: i32, label: &str, checked: bool| {
        AppendMenuW(menu, MF_STRING | if checked { MF_CHECKED } else { 0 }, id as usize, wide(label).as_ptr());
    };
    let line = |menu: HMENU| AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let menu = CreatePopupMenu();
    let toggle = match (active, french) {
        (true, true) => "Tout remettre en place",
        (true, false) => "Put everything back",
        (false, true) => "C'est parti",
        (false, false) => "Go",
    };
    add(menu, HK_TOGGLE, &format!("{toggle}\t{key}"), false);
    add(menu, HK_KICK, if french { "Coup de pied\tCtrl+Alt+Espace" } else { "Kick\tCtrl+Alt+Space" }, false);
    line(menu);
    for (i, &m) in MODES.iter().enumerate() {
        add(menu, PICK_MODE + i as i32, mode_name(m, french), active && m == mode);
    }
    line(menu);
    add(menu, HK_QUIT, if french { "Quitter\tCtrl+Alt+Fin" } else { "Quit\tCtrl+Alt+End" }, false);
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(window);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, window, null());
    DestroyMenu(menu);
    if picked != 0 {
        command(picked);
    }
}

fn command(id: i32) {
    with_app(|a| match id {
        HK_TOGGLE => a.toggle(),
        HK_KICK => {
            a.start();
            a.kick();
        }
        HK_DOWN => a.pull(Pull::Down),
        HK_UP => a.pull(Pull::Up),
        HK_LEFT => a.pull(Pull::Left),
        HK_RIGHT => a.pull(Pull::Right),
        HK_NEXT => a.set_mode(a.world.mode.next(1)),
        HK_PREVIOUS => a.set_mode(a.world.mode.next(-1)),
        HK_QUIT => {
            a.stop();
            unsafe { PostQuitMessage(0) };
        }
        _ => {
            if let Some(&mode) = MODES.get((id - PICK_MODE) as usize) {
                a.set_mode(mode);
            }
        }
    });
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => command(wp as i32),
        WM_TRAY => match lp as u32 {
            WM_LBUTTONDBLCLK => command(HK_TOGGLE),
            WM_RBUTTONUP => tray_menu(hwnd),
            _ => {}
        },
        // Closing or logging off: leave the desktop as we found it.
        WM_CLOSE => command(HK_QUIT),
        WM_ENDSESSION if wp != 0 => command(HK_QUIT),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
