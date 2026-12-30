//! Everything that has to know how Explorer builds the desktop.
use windows::{
    Win32::{Foundation::*, Graphics::Dwm::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
    core::*,
};

/// Where the wallpaper goes, and the sibling it must stay beneath.
pub struct Slot {
    pub parent: HWND,
    pub above: Option<HWND>,
}

/// Finds the layer between the wallpaper and the icons.
///
/// Since 24H2 Progman is a composited window that owns both SHELLDLL_DefView (icons)
/// and a WorkerW (wallpaper), so we slip between those two children. Before that, the icons
/// sat in a top-level window and the WorkerW right behind it was free to use.
pub fn slot() -> Option<Slot> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        // Undocumented but stable since Windows 8: ask Progman to split off a WorkerW.
        SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
        let icons = |parent| FindWindowExW(Some(parent), None, w!("SHELLDLL_DefView"), None).ok();
        let composited = GetWindowLongW(progman, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
        if composited {
            return Some(Slot { parent: progman, above: icons(progman) });
        }
        let mut host = None;
        while let Ok(next) = FindWindowExW(None, host, None, None) {
            host = Some(next);
            if icons(next).is_some()
                && let Ok(worker) = FindWindowExW(None, Some(next), w!("WorkerW"), None)
            {
                return Some(Slot { parent: worker, above: None });
            }
        }
        Some(Slot { parent: progman, above: icons(progman) })
    }
}

pub fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, rect: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<RECT>)).push(*rect) };
        true.into()
    }
    let mut list = Vec::new();
    unsafe { _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize)) };
    list
}

#[derive(Default)]
struct Cover {
    windows: Vec<RECT>,
    taskbars: Vec<RECT>,
}

/// Collects windows that certainly hide what is behind them. Doubtful ones are left out:
/// drawing a frame nobody sees is cheaper than freezing one somebody does.
unsafe extern "system" fn collect(hwnd: HWND, cover: LPARAM) -> BOOL {
    unsafe {
        let cover = &mut *(cover.0 as *mut Cover);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return true.into();
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, &mut name) as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        let mut rect = RECT::default();
        if matches!(name.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                cover.taskbars.push(rect);
            }
            return true.into();
        }
        if ex.contains(WS_EX_TRANSPARENT) || ex.contains(WS_EX_TOOLWINDOW) || matches!(name.as_str(), "Progman" | "WorkerW") {
            return true.into();
        }
        if ex.contains(WS_EX_LAYERED) {
            let (mut alpha, mut flags) = (0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let known = GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok();
            if !known || flags.contains(LWA_COLORKEY) || (flags.contains(LWA_ALPHA) && alpha < 255) {
                return true.into();
            }
        }
        let mut cloaked = 0u32;
        _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        if cloaked != 0 || DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rect as *mut _ as _, 16).is_err() {
            return true.into();
        }
        let captioned = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32).contains(WS_CAPTION);
        let info = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        _ = GetMonitorInfoW(info, &mut monitor);
        if captioned || minus(&[monitor.rcMonitor], &rect).is_empty() {
            cover.windows.push(rect);
        }
        true.into()
    }
}

/// `area` with `hole` cut out.
fn minus(area: &[RECT], hole: &RECT) -> Vec<RECT> {
    let mut out = Vec::with_capacity(area.len() + 3);
    for r in area {
        let (l, t) = (r.left.max(hole.left), r.top.max(hole.top));
        let (rt, b) = (r.right.min(hole.right), r.bottom.min(hole.bottom));
        if l >= rt || t >= b {
            out.push(*r);
            continue;
        }
        let parts = [
            RECT { bottom: t, ..*r },
            RECT { top: b, ..*r },
            RECT { left: r.left, top: t, right: l, bottom: b },
            RECT { left: rt, top: t, right: r.right, bottom: b },
        ];
        out.extend(parts.into_iter().filter(|p| p.left < p.right && p.top < p.bottom));
    }
    out
}

fn area(rects: &[RECT]) -> i64 {
    rects.iter().map(|r| (r.right - r.left) as i64 * (r.bottom - r.top) as i64).sum()
}

/// For each monitor, the bounding box of what can still be seen of it, or None.
pub fn visible(monitors: &[RECT]) -> Vec<Option<RECT>> {
    let mut cover = Cover::default();
    unsafe { _ = EnumWindows(Some(collect), LPARAM(&mut cover as *mut _ as isize)) };
    monitors.iter().map(|m| bounds(m, &cover)).collect()
}

fn bounds(monitor: &RECT, cover: &Cover) -> Option<RECT> {
    let left = cover.windows.iter().fold(vec![*monitor], |left, w| minus(&left, w));
    // The taskbar only shows a blur of us; it is not worth waking up for on its own.
    let clear = cover.taskbars.iter().fold(left.clone(), |left, w| minus(&left, w));
    if area(&clear) * 200 < area(&[*monitor]) {
        return None;
    }
    left.into_iter().reduce(|a, b| RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })
}

/// Asks Explorer to repaint the user's own wallpaper. Changes no setting.
pub fn restore() {
    unsafe { _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: RECT = RECT { left: 0, top: 0, right: 1000, bottom: 1000 };
    const BAR: RECT = RECT { left: 0, top: 950, right: 1000, bottom: 1000 };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }
    fn seen(windows: Vec<RECT>) -> Option<RECT> {
        bounds(&SCREEN, &Cover { windows, taskbars: vec![BAR] })
    }

    #[test]
    fn bare_desktop_is_all_visible() {
        assert_eq!(seen(vec![]), Some(SCREEN));
    }
    #[test]
    fn maximised_window_hides_everything() {
        assert_eq!(seen(vec![rect(0, 0, 1000, 950)]), None);
    }
    #[test]
    fn two_snapped_windows_hide_everything() {
        assert_eq!(seen(vec![rect(0, 0, 500, 950), rect(500, 0, 1000, 950)]), None);
    }
    #[test]
    fn half_covered_clips_to_the_rest() {
        assert_eq!(seen(vec![rect(0, 0, 600, 1000)]), Some(rect(600, 0, 1000, 1000)));
    }
    #[test]
    fn cutting_a_hole_keeps_the_area() {
        let left = minus(&[SCREEN], &rect(200, 200, 400, 500));
        assert_eq!(area(&left), 1_000_000 - 60_000);
    }
}
