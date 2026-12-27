use jfn_platform_abi::PhysicalSize;
use jfn_platform_abi::picture_in_picture::{
    DEFAULT_SCREEN_FRACTION, fit_display_fraction, minimum_control_size,
};
use parking_lot::Mutex;
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

fn hwnd_from_raw(raw: usize) -> HWND {
    HWND(raw as *mut c_void)
}

fn read_subtitles(playback: &jfn_playback::CoordinatorHandle) -> Option<(f64, bool, bool)> {
    let mpv = playback.player().mpv().ok()?;
    Some((
        mpv.get_property("sub-scale").ok()?,
        mpv.get_property_flag("sub-scale-by-window").ok()?,
        mpv.get_property_flag("sub-scale-with-window").ok()?,
    ))
}

fn set_subtitles(
    playback: &jfn_playback::CoordinatorHandle,
    scale: f64,
    by_window: bool,
    with_window: bool,
) {
    if let Ok(mpv) = playback.player().mpv()
        && let Err(e) = mpv
            .set_property_flag_async(0, "sub-scale-by-window", by_window)
            .and_then(|()| mpv.set_property_flag_async(0, "sub-scale-with-window", with_window))
            .and_then(|()| mpv.set_property_async(0, "sub-scale", scale))
    {
        tracing::warn!("PiP subtitles: {e}");
    }
}
struct WinState {
    hwnd_raw: usize,
    picture_in_picture_restore: Option<(RECT, isize)>,
    picture_in_picture_minimum: Option<PhysicalSize>,
    picture_in_picture_subtitles: Option<(f64, bool, bool)>,
    picture_in_picture_foreground_hook: Option<usize>,
}

impl WinState {
    const fn new() -> Self {
        Self {
            hwnd_raw: 0,
            picture_in_picture_restore: None,
            picture_in_picture_minimum: None,
            picture_in_picture_subtitles: None,
            picture_in_picture_foreground_hook: None,
        }
    }
}

static STATE: Mutex<WinState> = Mutex::new(WinState::new());

unsafe extern "system" fn win_pip_foreground_changed(
    _hook: HWINEVENTHOOK,
    event: u32,
    foreground: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND {
        return;
    }
    let pip = {
        let state = STATE.lock();
        state
            .picture_in_picture_restore
            .map(|_| state.hwnd_raw)
            .filter(|raw| *raw != 0)
    };
    let Some(pip) = pip.map(hwnd_from_raw) else {
        return;
    };
    if pip.0 == foreground.0 {
        return;
    }
    let _ = unsafe {
        SetWindowPos(
            pip,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

pub(crate) fn start_move(hwnd: HWND) {
    if !jfn_platform_abi::picture_in_picture::active() {
        return;
    }
    let _ = unsafe {
        PostMessageW(
            Some(hwnd),
            WM_SYSCOMMAND,
            WPARAM((SC_MOVE | HTCAPTION) as usize),
            LPARAM(0),
        )
    };
}

pub(crate) fn set(
    hwnd: HWND,
    playback: &jfn_playback::CoordinatorHandle,
    enabled: bool,
    aspect_ratio: f64,
) {
    if enabled {
        let mut restore = RECT::default();
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut restore) }
            .is_err()
        {
            return;
        }
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return;
        }
        let display = PhysicalSize {
            w: info.rcWork.right - info.rcWork.left,
            h: info.rcWork.bottom - info.rcWork.top,
        };
        let size = fit_display_fraction(display, aspect_ratio, DEFAULT_SCREEN_FRACTION);
        let minimum_size = minimum_control_size();
        let subtitle_settings = read_subtitles(playback);
        let x = info.rcWork.right - size.w;
        let y = info.rcWork.bottom - size.h;
        let original_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        {
            let mut state = STATE.lock();
            if state.picture_in_picture_restore.is_some() {
                return;
            }
            state.hwnd_raw = hwnd.0 as usize;
            state.picture_in_picture_restore = Some((restore, original_style));
            state.picture_in_picture_minimum = Some(minimum_size);
            state.picture_in_picture_subtitles = subtitle_settings;
        }
        let pip_style = (original_style as u32
            & !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0))
            | WS_THICKFRAME.0;
        unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, pip_style as isize) };
        if !unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                size.w,
                size.h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            )
        }
        .is_ok()
        {
            unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, original_style) };
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_NOTOPMOST),
                    restore.left,
                    restore.top,
                    restore.right - restore.left,
                    restore.bottom - restore.top,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                )
            };
            let mut state = STATE.lock();
            state.picture_in_picture_restore = None;
            state.picture_in_picture_minimum = None;
            state.picture_in_picture_subtitles = None;
            return;
        }
        if let Some(settings) = subtitle_settings {
            // Compensate for mpv's window-relative font shrink at the initial
            // PiP size; keep window-relative scaling enabled for user resizing.
            let subtitle_scale =
                (settings.0 * (display.h as f64 / size.h as f64) * 0.8 * 0.8).min(100.0);
            set_subtitles(playback, subtitle_scale, true, true);
        }
        jfn_platform_abi::picture_in_picture::notify(true);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_pip_foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if !hook.is_invalid() {
            STATE.lock().picture_in_picture_foreground_hook = Some(hook.0 as usize);
        }
    } else {
        let (restore, original_style, minimum) = {
            let mut state = STATE.lock();
            let Some((restore, original_style)) = state.picture_in_picture_restore else {
                return;
            };
            (
                restore,
                original_style,
                state.picture_in_picture_minimum.take(),
            )
        };
        unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, original_style) };
        if unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_NOTOPMOST),
                restore.left,
                restore.top,
                restore.right - restore.left,
                restore.bottom - restore.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            )
        }
        .is_ok()
        {
            let mut state = STATE.lock();
            let subtitle_settings = state.picture_in_picture_subtitles.take();
            let foreground_hook = state
                .picture_in_picture_foreground_hook
                .take()
                .map(|raw| HWINEVENTHOOK(raw as *mut c_void));
            state.picture_in_picture_restore = None;
            state.picture_in_picture_minimum = None;
            drop(state);
            if let Some(hook) = foreground_hook {
                let _ = unsafe { UnhookWinEvent(hook) };
            }
            if let Some(settings) = subtitle_settings {
                set_subtitles(playback, settings.0, settings.1, settings.2);
            }
            jfn_platform_abi::picture_in_picture::notify(false);
        } else {
            STATE.lock().picture_in_picture_minimum = minimum;
            let current_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
            let pip_style = (current_style as u32
                & !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0))
                | WS_THICKFRAME.0;
            unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, pip_style as isize) };
        }
    }
}

fn constrain_pip_sizing_rect(rect: &mut RECT, edge: u32, minimum: PhysicalSize) {
    if rect.right - rect.left < minimum.w {
        match edge {
            WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT => rect.left = rect.right - minimum.w,
            _ => rect.right = rect.left + minimum.w,
        }
    }
    if rect.bottom - rect.top < minimum.h {
        match edge {
            WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT => rect.top = rect.bottom - minimum.h,
            _ => rect.bottom = rect.top + minimum.h,
        }
    }
}

/// Called by the host window procedure with the message's original parameters.
pub(crate) unsafe fn constrain(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if !matches!(message, WM_GETMINMAXINFO | WM_SIZING | WM_WINDOWPOSCHANGING) {
        return false;
    }
    let minimum = {
        let state = STATE.lock();
        (state.hwnd_raw == hwnd.0 as usize)
            .then_some(state.picture_in_picture_minimum)
            .flatten()
    };
    if let Some(minimum) = minimum {
        match message {
            WM_GETMINMAXINFO if lparam.0 != 0 => {
                let minmax = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                minmax.ptMinTrackSize.x = minmax.ptMinTrackSize.x.max(minimum.w);
                minmax.ptMinTrackSize.y = minmax.ptMinTrackSize.y.max(minimum.h);
            }
            WM_SIZING if lparam.0 != 0 => {
                let rect = unsafe { &mut *(lparam.0 as *mut RECT) };
                constrain_pip_sizing_rect(rect, wparam.0 as u32, minimum);
            }
            WM_WINDOWPOSCHANGING if lparam.0 != 0 => {
                let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
                if !pos.flags.contains(SWP_NOSIZE) {
                    pos.cx = pos.cx.max(minimum.w);
                    pos.cy = pos.cy.max(minimum.h);
                }
            }
            _ => return false,
        }
        return true;
    }
    false
}
