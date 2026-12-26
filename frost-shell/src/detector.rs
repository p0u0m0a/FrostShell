use frost_shared::{AppConfig, Appearance, SceneKind};
use std::collections::HashMap;
use windows::core::PWSTR;
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE, GWL_STYLE,
    WS_CAPTION, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct MonitorWindowState {
    pub has_maximized: bool,
    pub has_fullscreen: bool,
}

#[derive(Debug, Default, Clone)]
pub struct SystemSceneSnapshot {
    pub start_menu_open: bool,
    pub search_menu_open: bool,
    pub battery_saver: bool,
    pub d3d_fullscreen: bool,
    pub foreground_monitor: Option<isize>,
    pub per_monitor: HashMap<isize, MonitorWindowState>,
}

const IGNORED_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "LockScreenBackstopFrame",
    "TaskListThumbnailWnd",
    "NotifyIconOverflowWindow",
    "EdgeUiInputTopWndClass",
    "Shell_InputSwitchTopLevelWindow",
    "ApplicationManager_DesktopShellWindow",
    "MultitaskingViewFrame",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "FrostShellSettings",
];

const IGNORED_FULLSCREEN_EXES: &[&str] = &[
    "explorer.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "textinputhost.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
    "webwallpaper32.exe",
    "lively.exe",
    "deskbox.exe",
];

fn get_visible_window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    let dwm_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok();
    if dwm_ok && rect.right > rect.left && rect.bottom > rect.top {
        return Some(rect);
    }
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        Some(rect)
    } else {
        None
    }
}

fn get_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn get_process_exe_name(hwnd: HWND) -> String {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok();
        let _ = CloseHandle(proc);
        if !ok || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit('\\').next().unwrap_or("").to_ascii_lowercase()
    }
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let res = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    res.is_ok() && cloaked != 0
}

fn get_monitor_rect(mon: HMONITOR) -> Option<RECT> {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            Some(mi.rcMonitor)
        } else {
            None
        }
    }
}

struct EnumCtx {
    fg_hwnd: HWND,
    per_monitor: HashMap<isize, MonitorWindowState>,
    monitor_rects: HashMap<isize, RECT>,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumCtx);

    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }

    if is_window_cloaked(hwnd) {
        return BOOL(1);
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
        return BOOL(1);
    }

    let cls = get_class_name(hwnd);
    if IGNORED_CLASSES.iter().any(|&c| c == cls) {
        return BOOL(1);
    }

    let Some(rect) = get_visible_window_rect(hwnd) else {
        return BOOL(1);
    };
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 10 || height <= 10 {
        return BOOL(1);
    }

    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mon_key = mon.0 as isize;
    let entry = ctx.per_monitor.entry(mon_key).or_default();

    let is_zoomed = IsZoomed(hwnd).as_bool();
    if is_zoomed {
        entry.has_maximized = true;
    }

    // 仅对当前前台窗口判定全屏（使用 DWM 真实可见边界，排除带标题栏的普通最大化窗口与桌面/壁纸/外壳进程），
    // 彻底避免 Wallpaper Engine / 悬浮窗 / Chrome / Edge / Electron 普通软件误触全屏导致任务栏还原！
    if hwnd == ctx.fg_hwnd {
        let mon_rect = *ctx
            .monitor_rects
            .entry(mon_key)
            .or_insert_with(|| get_monitor_rect(mon).unwrap_or_default());

        if mon_rect.right > mon_rect.left
            && rect.left <= mon_rect.left
            && rect.top <= mon_rect.top
            && rect.right >= mon_rect.right
            && rect.bottom >= mon_rect.bottom
        {
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let has_caption = (style & WS_CAPTION.0) != 0;
            if !(is_zoomed && has_caption) {
                let exe = get_process_exe_name(hwnd);
                if !IGNORED_FULLSCREEN_EXES.iter().any(|&e| e == exe) {
                    entry.has_fullscreen = true;
                }
            }
        }
    }

    BOOL(1)
}

pub fn capture_system_snapshot() -> SystemSceneSnapshot {
    let mut snap = SystemSceneSnapshot::default();

    // 1. 省电模式检测
    let mut power = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut power) }.is_ok() {
        snap.battery_saver = power.SystemStatusFlag != 0;
    }

    // 2. 仅检测真正的 D3D 独占全屏游戏（绝不使用 QUNS_BUSY，避免壁纸引擎/视频/办公软件误触发）
    if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
        snap.d3d_fullscreen = state == QUNS_RUNNING_D3D_FULL_SCREEN;
    }

    // 3. 前台窗口检测（开始菜单 / 搜索面板 / 前台显示器）
    let fg = unsafe { GetForegroundWindow() };
    if !fg.0.is_null() {
        let mon = unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
        snap.foreground_monitor = Some(mon.0 as isize);

        let exe = get_process_exe_name(fg);
        if exe == "startmenuexperiencehost.exe" {
            snap.start_menu_open = true;
        } else if exe == "searchhost.exe" || exe == "searchapp.exe" {
            snap.search_menu_open = true;
        }
    }

    // 4. 遍历顶层窗口检测每个显示器的最大化与全屏状态
    let mut ctx = EnumCtx {
        fg_hwnd: fg,
        per_monitor: HashMap::new(),
        monitor_rects: HashMap::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_windows_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }
    snap.per_monitor = ctx.per_monitor;

    snap
}

pub fn resolve_scene(
    config: &AppConfig,
    snap: &SystemSceneSnapshot,
    monitor_key: isize,
) -> (SceneKind, Appearance) {
    if !config.dynamic_rules_enabled {
        return (SceneKind::Desktop, config.desktop);
    }

    let mon_state = snap
        .per_monitor
        .get(&monitor_key)
        .copied()
        .unwrap_or_default();
    let is_fg_mon = snap.foreground_monitor == Some(monitor_key);

    if config.fullscreen.enabled && (mon_state.has_fullscreen || (snap.d3d_fullscreen && is_fg_mon)) {
        return (SceneKind::Fullscreen, config.fullscreen.appearance);
    }

    if config.start_menu.enabled && snap.start_menu_open {
        return (SceneKind::StartMenu, config.start_menu.appearance);
    }

    if config.search_menu.enabled && snap.search_menu_open {
        return (SceneKind::SearchMenu, config.search_menu.appearance);
    }

    if config.maximized.enabled && mon_state.has_maximized {
        return (SceneKind::Maximized, config.maximized.appearance);
    }

    if config.battery_saver.enabled && snap.battery_saver {
        return (SceneKind::BatterySaver, config.battery_saver.appearance);
    }

    (SceneKind::Desktop, config.desktop)
}
