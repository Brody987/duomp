use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_CENTER, SS_NOPREFIX};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETMARGINS, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, SetWindowTheme};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, GetKeyState, IsWindowEnabled, SetFocus, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB};
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::Tone;
use crate::system::wide;

const BACK: u32 = 0x12121A;
const CARD: u32 = 0x1E1E2A;
const EDGE: u32 = 0x3A3A4C;
const PINK: u32 = 0xEC488C;
const WHITE: u32 = 0xFFFFFF;
const SOFT: u32 = 0xB4B4C4;
const DIM: u32 = 0x77778A;
const GOOD: u32 = 0x5FD39A;
const WARN: u32 = 0xFFC46B;

const WIDTH: i32 = 520;
const HEIGHT: i32 = 640;
const NAME: &str = "DuompLauncher";
const TITLE: &str = "Duomp Launcher";
const CHANGED: u32 = WM_APP + 1;

const PORT: usize = 0;
const PLAY: usize = 1;
const UPDATE: usize = 2;
const VERSIONS: usize = 3;
const STATUS: usize = 4;
const HEADING: usize = 5;
const NEWS: usize = 6;
const MINE: usize = 7;
const NEWER: usize = 8;
const PARTS: [(&str, u32, [i32; 4]); 9] = [
    ("BUTTON", BS_OWNERDRAW as u32 | WS_TABSTOP, [40, 104, 440, 44]),
    ("BUTTON", BS_OWNERDRAW as u32 | WS_TABSTOP, [40, 160, 440, 72]),
    ("BUTTON", BS_OWNERDRAW as u32 | WS_TABSTOP, [40, 244, 440, 44]),
    ("STATIC", SS_CENTER | SS_NOPREFIX, [40, 302, 440, 20]),
    ("STATIC", SS_CENTER | SS_NOPREFIX, [40, 326, 440, 60]),
    ("STATIC", SS_NOPREFIX, [40, 408, 440, 20]),
    ("EDIT", ES_MULTILINE as u32 | ES_READONLY as u32 | WS_VSCROLL | WS_TABSTOP, [40, 432, 440, 156]),
    ("STATIC", SS_NOPREFIX, [40, 604, 160, 20]),
    ("BUTTON", BS_OWNERDRAW as u32 | WS_TABSTOP, [220, 598, 260, 28]),
];
const BAR: [i32; 4] = [40, 392, 440, 6];
const LOGO: [i32; 4] = [136, 32, 248, 48];

static WINDOW: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

#[derive(Clone, Copy)]
struct Ui {
    parts: [HWND; 9],
    fonts: [HFONT; 3],
    back: HBRUSH,
    card: HBRUSH,
    logo: *mut GpImage,
    hover: HWND,
    tone: Tone,
    first: bool,
    bar: Option<f32>,
}

thread_local! {
    static UI: Cell<Option<Ui>> = const { Cell::new(None) };
    static LEFT: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
    static CUT: Cell<i32> = const { Cell::new(0) };
    static SHOWN: RefCell<[String; 9]> = const { RefCell::new([const { String::new() }; 9]) };
}

pub fn changed() {
    let w = WINDOW.load(Relaxed);
    if !w.is_null() {
        // SAFETY: only a message, and one to a closed window is ignored.
        unsafe { PostMessageW(w, CHANGED, 0, 0) };
    }
}

pub fn other_is_open(tries: u32) -> bool {
    // SAFETY: strings that end in a nought; the mutex is held as long as we run.
    unsafe {
        for left in (0..=tries).rev() {
            let mine = CreateMutexW(std::ptr::null(), 0, wide("Local\\DuompLauncher").as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return false;
            }
            CloseHandle(mine);
            if left > 0 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let w = FindWindowW(wide(NAME).as_ptr(), std::ptr::null());
        if !w.is_null() {
            ShowWindow(w, SW_RESTORE);
            SetForegroundWindow(w);
        }
        true
    }
}

fn color(rgb: u32) -> COLORREF {
    (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().map(|s| (((a >> s & 255) as f32 * (1.0 - t) + (b >> s & 255) as f32 * t) as u32) << s).sum()
}

fn px(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

unsafe fn fonts(dpi: u32) -> [HFONT; 3] {
    let face = wide("Segoe UI");
    [(15, 400), (16, 600), (28, 800)].map(|(size, weight)| unsafe {
        CreateFontW(-px(size, dpi), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr())
    })
}

unsafe fn round(dc: HDC, r: RECT, corner: i32, fill: u32, edge: Option<(u32, f32)>) {
    unsafe {
        let (mut g, mut path) = (std::ptr::null_mut(), std::ptr::null_mut());
        GdipCreateFromHDC(dc, &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipCreatePath(FillModeAlternate, &mut path);
        let (x, y, w, h) = (r.left, r.top, r.right - r.left - 1, r.bottom - r.top - 1);
        let d = (corner * 2).min(w).min(h).max(1);
        GdipAddPathArcI(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArcI(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArcI(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArcI(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut brush = std::ptr::null_mut();
        GdipCreateSolidFill(0xFF00_0000 | fill, &mut brush);
        GdipFillPath(g, brush.cast(), path);
        GdipDeleteBrush(brush.cast());
        if let Some((rgb, wide)) = edge {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(0xFF00_0000 | rgb, wide, UnitPixel, &mut pen);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
    }
}

unsafe fn text(dc: HDC, s: &str, r: RECT, font: HFONT, rgb: u32, how: u32) {
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color(rgb));
        let (s, mut r) = (wide(s), r);
        DrawTextW(dc, s.as_ptr(), -1, &mut r, how | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, old);
    }
}

unsafe fn draw_button(ui: &Ui, d: &DRAWITEMSTRUCT) {
    unsafe {
        let which = d.CtlID as usize - 100;
        let dpi = GetDpiForWindow(d.hwndItem);
        let (off, down) = (d.itemState & ODS_DISABLED != 0, d.itemState & ODS_SELECTED != 0);
        let hover = ui.hover == d.hwndItem && !off;
        let light = |c: u32| if down { mix(c, 0, 0.18) } else if hover { mix(c, WHITE, 0.12) } else { c };
        let (r, w, h) = (d.rcItem, d.rcItem.right, d.rcItem.bottom);
        let (dc, bits) = (CreateCompatibleDC(d.hDC), CreateCompatibleBitmap(d.hDC, w, h));
        let was = SelectObject(dc, bits);
        FillRect(dc, &r, ui.back);
        let s = SHOWN.with_borrow(|s| s[which].clone());
        let corner = px(10, dpi);
        let focus = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
        let ring = |other: Option<(u32, f32)>| if focus { Some((WHITE, px(2, dpi) as f32)) } else { other };
        match which {
            PLAY => {
                round(dc, r, corner, if off { mix(PINK, BACK, 0.72) } else { light(PINK) }, ring(None));
                text(dc, &s, r, ui.fonts[2], if off { DIM } else { WHITE }, DT_CENTER);
            }
            UPDATE => {
                let (fill, edge, ink) = if ui.first && !off { (light(mix(PINK, BACK, 0.8)), PINK, WHITE) } else { (light(CARD), EDGE, if off { DIM } else { SOFT }) };
                round(dc, r, corner, fill, ring(Some((edge, px(1, dpi) as f32))));
                text(dc, &s, r, ui.fonts[1], ink, DT_CENTER);
            }
            PORT => {
                round(dc, r, corner, light(CARD), ring(Some((EDGE, px(1, dpi) as f32))));
                let pad = px(16, dpi);
                let label = RECT { left: pad, right: pad + px(76, dpi), ..r };
                text(dc, "Your port", label, ui.fonts[0], DIM, DT_LEFT);
                text(dc, &s, RECT { left: label.right, right: r.right - px(36, dpi), ..r }, ui.fonts[1], if off { DIM } else { WHITE }, DT_LEFT);
                text(dc, "\u{25BE}", RECT { left: r.right - px(34, dpi), right: r.right - px(10, dpi), ..r }, ui.fonts[1], SOFT, DT_CENTER);
            }
            _ => {
                if focus {
                    round(dc, r, px(6, dpi), BACK, ring(None));
                }
                text(dc, &s, r, ui.fonts[0], light(PINK), DT_RIGHT);
            }
        }
        BitBlt(d.hDC, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, was);
        DeleteObject(bits);
        DeleteDC(dc);
    }
}

unsafe fn paint(w: HWND, ui: &Ui) {
    unsafe {
        let mut p: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(w, &mut p);
        FillRect(dc, &p.rcPaint, ui.back);
        let dpi = GetDpiForWindow(w);
        let at = LOGO.map(|n| px(n, dpi));
        let mut g = std::ptr::null_mut();
        GdipCreateFromHDC(dc, &mut g);
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        GdipDrawImageRectI(g, ui.logo, at[0], at[1], at[2], at[3]);
        GdipDeleteGraphics(g);
        if let Some(part) = ui.bar {
            let [x, y, wd, h] = BAR.map(|n| px(n, dpi));
            round(dc, RECT { left: x, top: y, right: x + wd, bottom: y + h }, h / 2, EDGE, None);
            let done = ((wd as f32 * part) as i32).max(h);
            round(dc, RECT { left: x, top: y, right: x + done, bottom: y + h }, h / 2, PINK, None);
        }
        EndPaint(w, &p);
    }
}

unsafe fn arrange(w: HWND) {
    let Some(mut ui) = UI.get() else { return };
    unsafe {
        let dpi = GetDpiForWindow(w);
        let old = std::mem::replace(&mut ui.fonts, fonts(dpi));
        UI.set(Some(ui));
        for (i, (h, (_, _, at))) in ui.parts.iter().zip(PARTS).enumerate() {
            let mut at = at;
            if i == NEWS {
                at[3] -= CUT.get();
            } else if i > NEWS {
                at[1] -= CUT.get();
            }
            let [x, y, wd, hi] = at.map(|n| px(n, dpi));
            SendMessageW(*h, WM_SETFONT, ui.fonts[usize::from(i == HEADING)] as WPARAM, 0);
            SetWindowPos(*h, std::ptr::null_mut(), x, y, wd, hi, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let side = px(10, dpi) as u32;
        SendMessageW(ui.parts[NEWS], EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as WPARAM, (side << 16 | side) as LPARAM);
        for f in old {
            DeleteObject(f);
        }
        InvalidateRect(w, std::ptr::null(), 1);
    }
}

unsafe fn refresh(w: HWND) {
    let Some(mut ui) = UI.get() else { return };
    let (v, news, newer) = {
        let a = crate::app();
        (a.view(), a.news.clone(), a.newer_launcher)
    };
    let mut texts = [const { String::new() }; 9];
    texts[PORT] = v.port;
    texts[PLAY] = v.play.into();
    texts[UPDATE] = v.update;
    texts[VERSIONS] = v.versions;
    texts[STATUS] = v.status;
    texts[HEADING] = "What's new".into();
    texts[NEWS] = if news.is_empty() { "Loading...".into() } else { news };
    texts[MINE] = concat!("Launcher ", env!("CARGO_PKG_VERSION")).into();
    texts[NEWER] = newer.map(|n| format!("Launcher {} is out. Update it", crate::signed::dots(n))).unwrap_or_default();
    let recolor = (ui.tone, ui.first) != (v.tone, v.update_first);
    let bar = ui.bar != v.part;
    (ui.tone, ui.first, ui.bar) = (v.tone, v.update_first, v.part);
    UI.set(Some(ui));
    // SAFETY: our own window and controls, on their thread.
    unsafe {
        for (i, t) in texts.into_iter().enumerate() {
            if SHOWN.with_borrow(|s| s[i] != t) {
                let raw = wide(&t);
                SHOWN.with_borrow_mut(|s| s[i] = t);
                SetWindowTextW(ui.parts[i], raw.as_ptr());
                InvalidateRect(ui.parts[i], std::ptr::null(), 1);
            }
        }
        if recolor {
            InvalidateRect(ui.parts[STATUS], std::ptr::null(), 1);
            InvalidateRect(ui.parts[UPDATE], std::ptr::null(), 0);
        }
        for (i, on) in [(PLAY, v.play_on), (UPDATE, v.update_on), (PORT, v.part.is_none())] {
            if (IsWindowEnabled(ui.parts[i]) != 0) != on {
                if !on && GetFocus() == ui.parts[i] {
                    SetFocus(ui.parts[NEWS]);
                }
                EnableWindow(ui.parts[i], on as i32);
                if on && i == PLAY && GetFocus() == ui.parts[NEWS] {
                    SetFocus(ui.parts[PLAY]);
                }
            }
        }
        ShowWindow(ui.parts[NEWER], if newer.is_some() { SW_SHOWNA } else { SW_HIDE });
        if bar {
            let [x, y, wd, h] = BAR.map(|n| px(n, GetDpiForWindow(w)));
            InvalidateRect(w, &RECT { left: x, top: y, right: x + wd, bottom: y + h }, 0);
        }
    }
}

unsafe fn port_menu(w: HWND, button: HWND) {
    const PICK: usize = 1000;
    let (titles, chosen) = {
        let a = crate::app();
        (a.ports.iter().map(|p| format!("{}\t{}", p.title(), p.folder.display()).replace('&', "&&")).collect::<Vec<_>>(), a.chosen)
    };
    // SAFETY: a menu we own, and strings alive over each call. No lock is held while it is open.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        for (i, t) in titles.iter().enumerate() {
            AppendMenuW(menu, MF_STRING | if chosen == Some(i) { MF_CHECKED } else { 0 }, i + 1, wide(t).as_ptr());
        }
        if !titles.is_empty() {
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        }
        AppendMenuW(menu, MF_STRING, PICK, wide("Choose your port...").as_ptr());
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(button, &mut r);
        let n = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, r.left, r.bottom, 0, w, std::ptr::null()) as usize;
        DestroyMenu(menu);
        n
    };
    match picked {
        0 => {}
        PICK => {
            if let Some(file) = crate::system::choose(w) {
                crate::point_at(&file);
            }
        }
        n => crate::choose(n - 1),
    }
}

unsafe extern "system" fn handle(w: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this on the window's thread with what each message says it carries.
    unsafe {
        let ui = UI.get();
        match (message, ui) {
            (CHANGED, _) => refresh(w),
            (WM_PAINT, Some(ui)) => paint(w, &ui),
            (WM_ERASEBKGND, _) => return 1,
            (WM_DRAWITEM, Some(ui)) => {
                draw_button(&ui, &*(lp as *const DRAWITEMSTRUCT));
                return 1;
            }
            (WM_CTLCOLORSTATIC, Some(ui)) => {
                let which = ui.parts.iter().position(|h| *h as LPARAM == lp).unwrap_or(0);
                let tone = match ui.tone {
                    Tone::Calm => SOFT,
                    Tone::Good => GOOD,
                    Tone::Attention => WARN,
                };
                let (rgb, back, brush) = match which {
                    STATUS => (tone, BACK, ui.back),
                    HEADING => (WHITE, BACK, ui.back),
                    NEWS => (SOFT, CARD, ui.card),
                    MINE => (DIM, BACK, ui.back),
                    _ => (SOFT, BACK, ui.back),
                };
                SetTextColor(wp as HDC, color(rgb));
                SetBkColor(wp as HDC, color(back));
                return brush as LRESULT;
            }
            (WM_SETCURSOR, Some(mut ui)) => {
                let over = wp as HWND;
                let button = [PORT, PLAY, UPDATE, NEWER].iter().any(|i| ui.parts[*i] == over);
                let now = if button { over } else { std::ptr::null_mut() };
                if now != ui.hover {
                    let was = std::mem::replace(&mut ui.hover, now);
                    UI.set(Some(ui));
                    [was, now].iter().filter(|h| !h.is_null()).for_each(|h| {
                        InvalidateRect(*h, std::ptr::null(), 0);
                    });
                    SetTimer(w, 1, 100, None);
                }
                if button {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    return 1;
                }
                return DefWindowProcW(w, message, wp, lp);
            }
            (WM_TIMER, Some(mut ui)) => {
                let mut at = POINT { x: 0, y: 0 };
                GetCursorPos(&mut at);
                if ui.hover.is_null() || WindowFromPoint(at) != ui.hover {
                    let was = std::mem::replace(&mut ui.hover, std::ptr::null_mut());
                    UI.set(Some(ui));
                    KillTimer(w, 1);
                    if !was.is_null() {
                        InvalidateRect(was, std::ptr::null(), 0);
                    }
                }
            }
            (WM_COMMAND, Some(ui)) if wp >> 16 == 0 => match wp & 0xFFFF {
                1 => {
                    let at = GetFocus();
                    if [PORT, PLAY, UPDATE, NEWER].iter().any(|i| ui.parts[*i] == at) {
                        SendMessageW(at, BM_CLICK, 0, 0);
                    }
                }
                n if n == 100 + PORT => port_menu(w, ui.parts[PORT]),
                n if n == 100 + PLAY => crate::play_pressed(),
                n if n == 100 + UPDATE => crate::update_pressed(),
                n if n == 100 + NEWER => crate::update_launcher(),
                _ => {}
            },
            (WM_ACTIVATE, _) if wp & 0xFFFF == WA_INACTIVE as usize => {
                let at = GetFocus();
                if IsChild(w, at) != 0 {
                    LEFT.set(at);
                }
            }
            (WM_SETFOCUS, Some(ui)) => {
                let back = LEFT.get();
                SetFocus(if !back.is_null() && IsWindowEnabled(back) != 0 { back } else { ui.parts[NEWS] });
            }
            (WM_DPICHANGED, _) => {
                let r = &*(lp as *const RECT);
                SetWindowPos(w, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                arrange(w);
            }
            (WM_CLOSE, _) if crate::app().working.is_some_and(|(a, b)| b > 0 && a >= b) => {}
            (WM_DESTROY, _) => PostQuitMessage(0),
            _ => return DefWindowProcW(w, message, wp, lp),
        }
        0
    }
}

pub fn run(begin: impl FnOnce()) {
    // SAFETY: Windows' usual steps, on this one thread, with strings and structures alive over each call.
    unsafe {
        CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let me = GetModuleHandleW(std::ptr::null());
        let mut token = 0;
        let start = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        GdiplusStartup(&mut token, &start, std::ptr::null_mut());
        let png = include_bytes!("logo.png");
        let mut logo = std::ptr::null_mut();
        GdipCreateBitmapFromStream(SHCreateMemStream(png.as_ptr(), png.len() as u32), &mut logo);
        let back = CreateSolidBrush(color(BACK));
        let name = wide(NAME);
        let class = WNDCLASSW { lpfnWndProc: Some(handle), hInstance: me, lpszClassName: name.as_ptr(), hbrBackground: back, hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hIcon: LoadIconW(me, 1 as _), ..std::mem::zeroed() };
        RegisterClassW(&class);
        let (style, dpi) = (WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN, GetDpiForSystem());
        let size = |dpi| {
            let mut r = RECT { left: 0, top: 0, right: px(WIDTH, dpi), bottom: px(HEIGHT, dpi) };
            AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
            (r.right - r.left, r.bottom - r.top)
        };
        let (wd, h) = size(dpi);
        let mut free: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut free).cast(), 0);
        let over = h - (free.bottom - free.top);
        if over > 0 && free.bottom > free.top {
            CUT.set((over * 96 / dpi as i32 + 1).min(110));
        }
        let (wd, h) = (wd, h - px(CUT.get(), dpi));
        let (x, y) = ((free.left + free.right - wd) / 2, ((free.top + free.bottom - h) / 2).max(free.top));
        let w = CreateWindowExW(0, name.as_ptr(), wide(TITLE).as_ptr(), style, x, y, wd, h, std::ptr::null_mut(), std::ptr::null_mut(), me, std::ptr::null());
        if w.is_null() {
            return;
        }
        let (dark, caption) = (1i32, color(BACK));
        DwmSetWindowAttribute(w, 20, (&raw const dark).cast(), 4);
        DwmSetWindowAttribute(w, 35, (&raw const caption).cast(), 4);
        let mut i = 100;
        let parts = PARTS.map(|(class, style, _)| {
            let part = CreateWindowExW(0, wide(class).as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | style, 0, 0, 0, 0, w, i as _, me, std::ptr::null());
            i += 1;
            part
        });
        SetWindowTheme(parts[NEWS], wide("DarkMode_Explorer").as_ptr(), std::ptr::null());
        UI.set(Some(Ui { parts, fonts: [std::ptr::null_mut(); 3], back, card: CreateSolidBrush(color(CARD)), logo: logo.cast(), hover: std::ptr::null_mut(), tone: Tone::Calm, first: false,
            bar: None }));
        let (wd, h) = size(GetDpiForWindow(w));
        SetWindowPos(w, std::ptr::null_mut(), 0, 0, wd, h - px(CUT.get(), GetDpiForWindow(w)), SWP_NOMOVE | SWP_NOZORDER);
        arrange(w);
        WINDOW.store(w, Relaxed);
        refresh(w);
        ShowWindow(w, SW_SHOWNORMAL);
        SetFocus(parts[PLAY]);
        begin();
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            if m.message == WM_KEYDOWN {
                let key = m.wParam as u16;
                if m.hwnd == parts[NEWS] && key == VK_TAB {
                    SetFocus(GetNextDlgTabItem(w, m.hwnd, (GetKeyState(VK_SHIFT as i32) < 0) as i32));
                    continue;
                }
                if key == VK_ESCAPE || key == VK_RETURN && m.lParam & 1 << 30 != 0 {
                    continue;
                }
            }
            if IsDialogMessageW(w, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
