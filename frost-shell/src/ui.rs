use crate::autostart;
use crate::conflict;
use crate::detector::{capture_system_snapshot, resolve_scene};
use crate::fluent_ui::{
    apply_win11_window_chrome, paint_fluent_window, FluentFonts, FluentTheme, HitAction, HitRegion,
    NavTab, RenderView, SliderId, LOGICAL_H, LOGICAL_W,
};
use crate::icon::create_app_icon;
use crate::taskbar::{
    apply_composition, attached_flyout_host_count, enumerate_taskbars, force_reapply_composition,
    get_windows_build, is_system_light_theme, is_windows_11, reset_input_switcher_gate,
    restore_all_taskbars, tap_runtime_dir, trigger_active_host_tap_injection,
    trigger_input_switcher_fast_scan, trigger_win11_tap_injection, write_flyout_state_file,
};
use frost_shared::{
    to_wide_null, AppConfig, Appearance, FlyoutConfigs, FlyoutKind, FlyoutRule, SceneKind,
    SharedStateChannel, TaskbarStyle, SHM_VERSION, XAML_BG_HIDE, XAML_BG_LIQUID_GLASS,
    XAML_BG_RESTORE, XAML_BG_SOLID,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetClassNameW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, IsWindowVisible, KillTimer, LoadCursorW,
    MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer, ShowWindow, TrackPopupMenu,
    TranslateMessage, CW_USEDEFAULT, EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, HICON, HMENU, IDC_ARROW, IDC_HAND, IDYES,
    MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE,
    SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WINDOW_EX_STYLE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_ENDSESSION, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_REFRESH_NOW: u32 = WM_APP + 2;
const WM_SCAN_ENDPOINTS: u32 = WM_APP + 3;
const WM_ATTACH_ACTIVE_HOST: u32 = WM_APP + 4;
const WM_SWITCH_TAB: u32 = WM_APP + 10;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

const TIMER_POLL: usize = 1;
const TIMER_TAP_RETRY: usize = 2;
const TIMER_STATUS_UI: usize = 3;

const TRAY_ID: u32 = 1001;

// 托盘菜单命令 ID
const IDM_OPEN_SETTINGS: usize = 2001;
const IDM_STYLE_CLEAR: usize = 2010;
const IDM_STYLE_ACRYLIC: usize = 2011;
const IDM_STYLE_BLUR: usize = 2012;
const IDM_STYLE_OPAQUE: usize = 2013;
const IDM_STYLE_NORMAL: usize = 2014;
const IDM_STYLE_LIQUID_GLASS: usize = 2015;
const IDM_TOGGLE_DYNAMIC: usize = 2030;
const IDM_TOGGLE_BOUNCE: usize = 2032;
const IDM_TOGGLE_FLY_OVERFLOW: usize = 2033;
const IDM_TOGGLE_FLY_START: usize = 2034;
const IDM_TOGGLE_FLY_CONTROL: usize = 2035;
const IDM_TOGGLE_FLY_NOTIF: usize = 2036;
const IDM_TOGGLE_FLY_INPUT: usize = 2037;
const IDM_TOGGLE_AUTOSTART: usize = 2031;
const IDM_REINJECT_TAP: usize = 2040;
const IDM_CLEAN_CONFLICT: usize = 2041;
const IDM_EXIT: usize = 2099;

static EVENT_DIRTY: AtomicBool = AtomicBool::new(false);
static HOST_HWND_RAW: AtomicIsize = AtomicIsize::new(0);

enum DeferredModal {
    None,
    CleanConflict,
    PickTaskbarColor,
    PickFlyoutColor,
}

struct SettingsWindowState {
    hwnd: HWND,
    scale: f32,
    fonts: FluentFonts,
    active_tab: NavTab,
    selected_scene: SceneKind,
    selected_flyout: FlyoutKind,
    hovered: Option<HitAction>,
    dragging_slider: Option<(SliderId, i32, i32)>, // (id, track_x, track_w)
    tracking_mouse: bool,
    hits: Vec<HitRegion>,
    custom_colors: [COLORREF; 16],
    footer_toast: Option<(String, std::time::Instant)>,
}

pub struct AppRuntime {
    host_hwnd: HWND,
    icon: Option<HICON>,
    config: AppConfig,
    config_path: PathBuf,
    channel: Arc<SharedStateChannel>,
    wm_taskbar_created: u32,
    wm_show_settings: u32,
    win_build: u32,
    is_win11: bool,
    last_primary_scene: SceneKind,
    last_start_or_search_open: bool,
    last_fg_hwnd: isize,
    last_any_maximized: bool,
    force_reapply_ticks: u8,
    cached_conflict: Option<String>,
    last_conflict_check: std::time::Instant,
    hooks: Vec<HWINEVENTHOOK>,
    settings: Option<SettingsWindowState>,
    restored: bool,
}

thread_local! {
    static APP_STATE: RefCell<Option<Box<AppRuntime>>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut AppRuntime) -> R) -> Option<R> {
    APP_STATE.with(|cell| {
        let mut opt = cell.try_borrow_mut().ok()?;
        opt.as_deref_mut().map(f)
    })
}

unsafe extern "system" fn win_event_callback(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    let raw = HOST_HWND_RAW.load(Ordering::Acquire);
    if !hwnd.0.is_null() && raw != 0 {
        if (event == EVENT_OBJECT_CREATE || event == EVENT_OBJECT_SHOW) && id_object == 0 {
            let mut buf = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut buf) as usize;
            if len > 0 {
                let cls = String::from_utf16_lossy(&buf[..len]);
                if cls == "Shell_InputSwitchTopLevelWindow" {
                    let _ = PostMessageW(
                        HWND(raw as *mut _),
                        WM_SCAN_ENDPOINTS,
                        WPARAM(hwnd.0 as usize),
                        LPARAM(0),
                    );
                }
            }
        } else if (event == EVENT_OBJECT_HIDE || event == EVENT_OBJECT_DESTROY) && id_object == 0 {
            let mut buf = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut buf) as usize;
            if len > 0 {
                let cls = String::from_utf16_lossy(&buf[..len]);
                if cls == "Shell_InputSwitchTopLevelWindow" {
                    reset_input_switcher_gate();
                }
            }
        } else if event == EVENT_SYSTEM_FOREGROUND {
            let mut buf = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut buf) as usize;
            let cls = if len > 0 {
                String::from_utf16_lossy(&buf[..len])
            } else {
                String::new()
            };
            if cls == "Shell_InputSwitchTopLevelWindow" {
                let _ = PostMessageW(
                    HWND(raw as *mut _),
                    WM_SCAN_ENDPOINTS,
                    WPARAM(hwnd.0 as usize),
                    LPARAM(0),
                );
            } else {
                let mut pid = 0u32;
                windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                    hwnd,
                    Some(&mut pid),
                );
                if pid != 0 {
                    let _ = PostMessageW(
                        HWND(raw as *mut _),
                        WM_ATTACH_ACTIVE_HOST,
                        WPARAM(pid as usize),
                        LPARAM(0),
                    );
                }
            }
        }
    }
    if !EVENT_DIRTY.swap(true, Ordering::AcqRel) {
        if raw != 0 {
            let _ = PostMessageW(HWND(raw as *mut _), WM_REFRESH_NOW, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn show_existing_instance_message() -> u32 {
    let name = to_wide_null("FrostShellShowSettings");
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

pub fn run_app(channel: Arc<SharedStateChannel>, open_settings_on_start: bool) {
    let config_path = AppConfig::config_path();
    let config = if config_path.exists() {
        AppConfig::load_or_default(&config_path)
    } else {
        default_theme_aware_config()
    };
    let win_build = get_windows_build();
    let is_win11 = is_windows_11();

    let hinstance: HINSTANCE =
        unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into() };
    let icon = create_app_icon();

    let host_class = to_wide_null("FrostShellHost");
    let settings_class = to_wide_null("FrostShellSettings");

    unsafe {
        let wc_host = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(host_wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(host_class.as_ptr()),
            hIcon: icon.unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc_host);

        let wc_settings = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(settings_class.as_ptr()),
            hIcon: icon.unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc_settings);
    }

    let host_title = to_wide_null("FrostShell Host");
    let host_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(host_class.as_ptr()),
            PCWSTR(host_title.as_ptr()),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
        .expect("Failed to create host window")
    };
    HOST_HWND_RAW.store(host_hwnd.0 as isize, Ordering::Release);

    let wm_taskbar_created = unsafe {
        let msg = to_wide_null("TaskbarCreated");
        RegisterWindowMessageW(PCWSTR(msg.as_ptr()))
    };
    let wm_show_settings = show_existing_instance_message();

    let mut hooks = Vec::new();
    let hook_events = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
    ];
    for (ev_min, ev_max) in hook_events {
        let h = unsafe {
            SetWinEventHook(
                ev_min,
                ev_max,
                None,
                Some(win_event_callback),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if !h.is_invalid() {
            hooks.push(h);
        }
    }

    let runtime = Box::new(AppRuntime {
        host_hwnd,
        icon,
        config,
        config_path,
        channel: channel.clone(),
        wm_taskbar_created,
        wm_show_settings,
        win_build,
        is_win11,
        last_primary_scene: SceneKind::Desktop,
        last_start_or_search_open: false,
        last_fg_hwnd: 0,
        last_any_maximized: false,
        force_reapply_ticks: 4,
        cached_conflict: conflict::quick_running_conflict_label(),
        last_conflict_check: std::time::Instant::now(),
        hooks,
        settings: None,
        restored: false,
    });

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(runtime);
    });

    with_app(|app| {
        autostart::sync_path_if_enabled();
        app.add_tray_icon();
        if app.is_win11 {
            app.write_flyout_snapshot(false);
            trigger_win11_tap_injection(app.channel.clone(), true);
        }
        app.apply_taskbar_tick();
        unsafe {
            SetTimer(
                app.host_hwnd,
                TIMER_POLL,
                app.config.poll_interval_ms.max(60),
                None,
            );
            if app.is_win11 {
                SetTimer(app.host_hwnd, TIMER_TAP_RETRY, 2000, None);
            }
        }
        if open_settings_on_start {
            app.open_settings_window();
        }
    });

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let settings_hwnd = with_app(|app| app.settings.as_ref().map(|s| s.hwnd)).flatten();
    if let Some(sh) = settings_hwnd {
        unsafe {
            let _ = DestroyWindow(sh);
        }
    }
    with_app(|app| {
        app.cleanup_on_exit();
    });
    APP_STATE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

impl AppRuntime {
    fn add_tray_icon(&self) {
        let mut tip = [0u16; 128];
        let tip_text = "FrostShell 霜壳 (Rust 轻量版)\n左键打开设置 / 右键快捷菜单";
        for (i, ch) in tip_text.encode_utf16().take(127).enumerate() {
            tip[i] = ch;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.host_hwnd,
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: self.icon.unwrap_or_default(),
            szTip: tip,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    fn remove_tray_icon(&self) {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.host_hwnd,
            uID: TRAY_ID,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    fn cleanup_on_exit(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        unsafe {
            let _ = KillTimer(self.host_hwnd, TIMER_POLL);
            let _ = KillTimer(self.host_hwnd, TIMER_TAP_RETRY);
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
        }
        self.remove_tray_icon();
        restore_all_taskbars(&self.channel);
        if let Some(icon) = self.icon.take() {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }

    fn active_preview_scene(&self) -> Option<(SceneKind, Appearance)> {
        let ui = self.settings.as_ref()?;
        if ui.active_tab != NavTab::Taskbar {
            return None;
        }
        unsafe {
            if !IsWindowVisible(ui.hwnd).as_bool() {
                return None;
            }
            let fg = GetForegroundWindow();
            if fg == ui.hwnd {
                let (_, app) = self.config.scene_appearance(ui.selected_scene);
                return Some((ui.selected_scene, app));
            }
        }
        None
    }

    fn apply_taskbar_tick(&mut self) {
        let taskbars = enumerate_taskbars();
        if taskbars.is_empty() {
            return;
        }

        let snap = capture_system_snapshot();
        let win11_tap_ready =
            self.is_win11 && self.channel.state().tap_connected.load(Ordering::Acquire) != 0;
        let preview = self.active_preview_scene();

        let prev_scene = self.last_primary_scene;
        let start_or_search_open = snap.start_menu_open || snap.search_menu_open;
        let start_or_search_changed = start_or_search_open != self.last_start_or_search_open;
        self.last_start_or_search_open = start_or_search_open;

        let cur_fg = unsafe { GetForegroundWindow() }.0 as isize;
        let fg_changed = cur_fg != self.last_fg_hwnd;
        self.last_fg_hwnd = cur_fg;

        let any_maximized = snap.per_monitor.values().any(|s| s.has_maximized);
        let max_changed = any_maximized != self.last_any_maximized;
        self.last_any_maximized = any_maximized;

        if fg_changed || max_changed || start_or_search_changed {
            self.force_reapply_ticks = 4;
        }
        let burst_reapply = self.force_reapply_ticks > 0;
        if self.force_reapply_ticks > 0 {
            self.force_reapply_ticks -= 1;
        }

        let mut primary_appearance: Option<Appearance> = None;
        let mut any_scene_changed = false;

        for tb in &taskbars {
            let (scene, appearance) = if let Some(p) = preview {
                p
            } else {
                resolve_scene(&self.config, &snap, tb.monitor.0 as isize)
            };
            let scene_changed = scene != prev_scene;
            if scene_changed {
                any_scene_changed = true;
            }
            if tb.is_primary || primary_appearance.is_none() {
                if tb.is_primary {
                    self.last_primary_scene = scene;
                }
                primary_appearance = Some(appearance);
            }
            if scene_changed
                || burst_reapply
                || start_or_search_open
                || matches!(scene, SceneKind::StartMenu | SceneKind::SearchMenu)
            {
                force_reapply_composition(tb.hwnd, appearance, win11_tap_ready);
            } else {
                apply_composition(tb.hwnd, appearance, win11_tap_ready);
            }
        }

        if self.is_win11 {
            let app = primary_appearance.unwrap_or_else(Appearance::normal);
            let (bg_mode, hide_border) = match app.style {
                TaskbarStyle::Normal => (XAML_BG_RESTORE, false),
                TaskbarStyle::Clear | TaskbarStyle::Blur | TaskbarStyle::Acrylic => {
                    (XAML_BG_HIDE, !app.show_line)
                }
                TaskbarStyle::LiquidGlass => (XAML_BG_LIQUID_GLASS, !app.show_line),
                TaskbarStyle::Opaque => (XAML_BG_SOLID, !app.show_line),
            };
            let flyout_specs = self.config.flyouts.to_wire_specs(is_system_light_theme());
            self.channel.update_xaml_appearance(
                bg_mode,
                app.color,
                hide_border,
                self.config.icon_bounce_enabled,
                self.config.icon_hover_effect.to_wire_code(),
                self.config.icon_bounce_height,
                flyout_specs,
            );
            if burst_reapply || any_scene_changed {
                self.channel.force_notify();
            }
        }
    }

    fn save_config(&self) {
        let _ = self.config.save(&self.config_path);
    }

    fn write_flyout_snapshot(&self, shutdown: bool) {
        if self.is_win11 {
            let specs = self.config.flyouts.to_wire_specs(is_system_light_theme());
            write_flyout_state_file(specs, shutdown);
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        if let Some(ref mut ui) = self.settings {
            ui.footer_toast = Some((msg.into(), std::time::Instant::now()));
        }
    }

    fn invalidate_settings(&self) {
        if let Some(ref ui) = self.settings {
            unsafe {
                let _ = InvalidateRect(ui.hwnd, None, false);
            }
        }
    }

    fn build_tray_menu(&self) -> Option<HMENU> {
        unsafe {
            let hmenu = CreatePopupMenu().ok()?;

            let append = |id: usize, text: &str, checked: bool| {
                let w = to_wide_null(text);
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(hmenu, flags, id, PCWSTR(w.as_ptr()));
            };
            let sep = || {
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            };

            append(IDM_OPEN_SETTINGS, "打开设置窗口...", false);
            sep();

            let style = self.config.desktop.style;
            append(
                IDM_STYLE_CLEAR,
                "桌面样式：完全透明",
                style == TaskbarStyle::Clear,
            );
            append(
                IDM_STYLE_ACRYLIC,
                "桌面样式：亚克力磨砂",
                style == TaskbarStyle::Acrylic,
            );
            append(
                IDM_STYLE_BLUR,
                "桌面样式：毛玻璃模糊",
                style == TaskbarStyle::Blur,
            );
            append(
                IDM_STYLE_LIQUID_GLASS,
                "桌面样式：液态玻璃",
                style == TaskbarStyle::LiquidGlass,
            );
            append(
                IDM_STYLE_OPAQUE,
                "桌面样式：纯色填充",
                style == TaskbarStyle::Opaque,
            );
            append(
                IDM_STYLE_NORMAL,
                "桌面样式：系统原色",
                style == TaskbarStyle::Normal,
            );
            sep();

            append(
                IDM_TOGGLE_DYNAMIC,
                "启用动态场景切换（最大化/全屏/开始菜单）",
                self.config.dynamic_rules_enabled,
            );
            if self.is_win11 {
                append(
                    IDM_TOGGLE_BOUNCE,
                    "鼠标悬停任务栏图标弹跳动画",
                    self.config.icon_bounce_enabled,
                );
                sep();
                append(
                    IDM_TOGGLE_FLY_OVERFLOW,
                    "面板美化：隐藏图标溢出栏",
                    self.config.flyouts.overflow.enabled,
                );
                append(
                    IDM_TOGGLE_FLY_START,
                    "面板美化：开始菜单",
                    self.config.flyouts.start_menu.enabled,
                );
                append(
                    IDM_TOGGLE_FLY_CONTROL,
                    "面板美化：快捷控制中心",
                    self.config.flyouts.control_center.enabled,
                );
                append(
                    IDM_TOGGLE_FLY_NOTIF,
                    "面板美化：通知中心与日历",
                    self.config.flyouts.notifications.enabled,
                );
                append(
                    IDM_TOGGLE_FLY_INPUT,
                    "面板美化：键盘布局（输入法切换）",
                    self.config.flyouts.input_switcher.enabled,
                );
            }
            append(IDM_TOGGLE_AUTOSTART, "开机自动启动", autostart::is_enabled());
            sep();

            append(IDM_CLEAN_CONFLICT, "一键检测并清理冲突软件...", false);
            if self.is_win11 {
                append(IDM_REINJECT_TAP, "重新挂载 Win11 XAML TAP", false);
            }
            append(IDM_EXIT, "退出并还原任务栏", false);

            Some(hmenu)
        }
    }

    fn ensure_sensible_color_for_style(app: &mut Appearance) {
        let light = is_system_light_theme();
        let default_rgb: u32 = if light { 0x00F3_F3F3 } else { 0x0018_181C };
        match app.style {
            TaskbarStyle::Acrylic => {
                if app.alpha() == 0 {
                    app.set_alpha(0x66);
                }
                if (app.color & 0x00FF_FFFF) == 0 {
                    app.color = ((app.alpha() as u32) << 24) | default_rgb;
                }
            }
            TaskbarStyle::LiquidGlass => {
                let glass_rgb: u32 = if light { 0x00F0_F8FF } else { 0x00CF_E6FF };
                if app.alpha() == 0 {
                    app.set_alpha(if light { 42 } else { 34 });
                }
                if (app.color & 0x00FF_FFFF) == 0 {
                    app.color = ((app.alpha() as u32) << 24) | glass_rgb;
                }
                app.show_line = true;
            }
            TaskbarStyle::Opaque => {
                if app.alpha() == 0 {
                    app.set_alpha(0xDC);
                }
                if (app.color & 0x00FF_FFFF) == 0 {
                    app.color = ((app.alpha() as u32) << 24) | default_rgb;
                }
            }
            _ => {}
        }
    }

    fn ensure_sensible_flyout_color(rule: &mut FlyoutRule) {
        let light = is_system_light_theme();
        let default_rgb: u32 = if light { 0x00E6_E6E6 } else { 0x0028_2828 };
        match rule.style {
            TaskbarStyle::Acrylic => {
                if rule.alpha() == 0 {
                    rule.set_alpha(if light { 45 } else { 55 });
                }
                if (rule.color & 0x00FF_FFFF) == 0 {
                    rule.color = ((rule.alpha() as u32) << 24) | default_rgb;
                }
            }
            TaskbarStyle::LiquidGlass => {
                let glass_rgb: u32 = if light { 0x00F0_F8FF } else { 0x00D2_E8FF };
                if rule.alpha() == 0 {
                    rule.set_alpha(if light { 38 } else { 32 });
                }
                if (rule.color & 0x00FF_FFFF) == 0 {
                    rule.color = ((rule.alpha() as u32) << 24) | glass_rgb;
                }
            }
            TaskbarStyle::Opaque => {
                if rule.alpha() == 0 {
                    rule.set_alpha(210);
                }
                if (rule.color & 0x00FF_FFFF) == 0 {
                    rule.color = ((rule.alpha() as u32) << 24) | default_rgb;
                }
            }
            _ => {}
        }
    }

    fn handle_tray_command(&mut self, cmd: usize) {
        match cmd {
            IDM_OPEN_SETTINGS => self.open_settings_window(),
            IDM_STYLE_CLEAR => {
                self.config.desktop.style = TaskbarStyle::Clear;
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_STYLE_ACRYLIC => {
                self.config.desktop.style = TaskbarStyle::Acrylic;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_STYLE_BLUR => {
                self.config.desktop.style = TaskbarStyle::Blur;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_STYLE_LIQUID_GLASS => {
                self.config.desktop.style = TaskbarStyle::LiquidGlass;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_STYLE_OPAQUE => {
                self.config.desktop.style = TaskbarStyle::Opaque;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_STYLE_NORMAL => {
                self.config.desktop.style = TaskbarStyle::Normal;
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_TOGGLE_DYNAMIC => {
                self.config.dynamic_rules_enabled = !self.config.dynamic_rules_enabled;
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_TOGGLE_BOUNCE => {
                self.config.icon_bounce_enabled = !self.config.icon_bounce_enabled;
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_TOGGLE_FLY_OVERFLOW => {
                self.config.flyouts.overflow.enabled = !self.config.flyouts.overflow.enabled;
                self.sync_flyout_changes();
            }
            IDM_TOGGLE_FLY_START => {
                self.config.flyouts.start_menu.enabled = !self.config.flyouts.start_menu.enabled;
                self.sync_flyout_changes();
            }
            IDM_TOGGLE_FLY_CONTROL => {
                self.config.flyouts.control_center.enabled =
                    !self.config.flyouts.control_center.enabled;
                self.sync_flyout_changes();
            }
            IDM_TOGGLE_FLY_NOTIF => {
                self.config.flyouts.notifications.enabled =
                    !self.config.flyouts.notifications.enabled;
                self.sync_flyout_changes();
            }
            IDM_TOGGLE_FLY_INPUT => {
                self.config.flyouts.input_switcher.enabled =
                    !self.config.flyouts.input_switcher.enabled;
                self.sync_flyout_changes();
            }
            IDM_TOGGLE_AUTOSTART => {
                let next = !autostart::is_enabled();
                autostart::set_enabled(next);
                self.invalidate_settings();
            }
            IDM_REINJECT_TAP => {
                self.write_flyout_snapshot(false);
                trigger_win11_tap_injection(self.channel.clone(), true);
                self.force_reapply_ticks = 6;
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            IDM_CLEAN_CONFLICT => {}
            IDM_EXIT => {
                self.cleanup_on_exit();
                unsafe { PostQuitMessage(0) };
            }
            _ => {}
        }
    }

    fn sync_flyout_changes(&mut self) {
        self.save_config();
        self.write_flyout_snapshot(false);
        self.apply_taskbar_tick();
        self.invalidate_settings();
    }

    fn refresh_conflict_cache(&mut self, force: bool) {
        if force || self.last_conflict_check.elapsed().as_secs() >= 4 {
            self.cached_conflict = conflict::quick_running_conflict_label();
            self.last_conflict_check = std::time::Instant::now();
        }
    }

    fn open_settings_window(&mut self) {
        if let Some(ref s) = self.settings {
            let theme = FluentTheme::for_system(is_system_light_theme());
            apply_win11_window_chrome(s.hwnd, &theme);
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_SHOW);
                let _ = ShowWindow(s.hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(s.hwnd);
                let _ = InvalidateRect(s.hwnd, None, false);
            }
            return;
        }

        let hinstance: HINSTANCE =
            unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into() };
        let cls = to_wide_null("FrostShellSettings");
        let title = to_wide_null("FrostShell 霜壳");

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                LOGICAL_W,
                LOGICAL_H,
                None,
                None,
                hinstance,
                None,
            )
            .expect("Failed to create settings window")
        };

        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let client_w = (LOGICAL_W as f32 * scale).round() as i32;
        let client_h = (LOGICAL_H as f32 * scale).round() as i32;

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        unsafe {
            let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE::default(), dpi);
            let win_w = rc.right - rc.left;
            let win_h = rc.bottom - rc.top;
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            let _ = MoveWindow(hwnd, (sw - win_w) / 2, (sh - win_h) / 2, win_w, win_h, false);
        }

        let theme = FluentTheme::for_system(is_system_light_theme());
        apply_win11_window_chrome(hwnd, &theme);

        let fonts = FluentFonts::create(dpi);
        self.settings = Some(SettingsWindowState {
            hwnd,
            scale,
            fonts,
            active_tab: NavTab::Taskbar,
            selected_scene: SceneKind::Desktop,
            selected_flyout: FlyoutKind::Overflow,
            hovered: None,
            dragging_slider: None,
            tracking_mouse: false,
            hits: Vec::new(),
            custom_colors: [COLORREF(0x0020_2020); 16],
            footer_toast: None,
        });

        unsafe {
            SetTimer(hwnd, TIMER_STATUS_UI, 900, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    fn update_slider_from_x(&mut self, id: SliderId, mx: i32, track_x: i32, track_w: i32) {
        let frac = ((mx - track_x) as f32 / track_w.max(1) as f32).clamp(0.0, 1.0);
        match id {
            SliderId::TaskbarAlpha => {
                let Some(scene) = self.settings.as_ref().map(|u| u.selected_scene) else {
                    return;
                };
                let (en, mut app) = self.config.scene_appearance(scene);
                let new_a = (frac * 255.0).round() as u8;
                if app.alpha() != new_a {
                    app.set_alpha(new_a);
                    self.config.set_scene_appearance(scene, en, app);
                    self.apply_taskbar_tick();
                    self.invalidate_settings();
                }
            }
            SliderId::FlyoutAlpha => {
                let Some(kind) = self.settings.as_ref().map(|u| u.selected_flyout) else {
                    return;
                };
                let mut rule = self.config.flyouts.get(kind);
                let new_a = (frac * 255.0).round() as u8;
                if rule.alpha() != new_a {
                    rule.set_alpha(new_a);
                    *self.config.flyouts.get_mut(kind) = rule;
                    self.write_flyout_snapshot(false);
                    self.apply_taskbar_tick();
                    self.invalidate_settings();
                }
            }
            SliderId::FlyoutBlur => {
                let Some(kind) = self.settings.as_ref().map(|u| u.selected_flyout) else {
                    return;
                };
                let mut rule = self.config.flyouts.get(kind);
                let new_b = (4.0 + frac * 36.0).round().clamp(4.0, 40.0) as u8;
                if rule.blur_radius != new_b {
                    rule.blur_radius = new_b;
                    *self.config.flyouts.get_mut(kind) = rule;
                    self.write_flyout_snapshot(false);
                    self.apply_taskbar_tick();
                    self.invalidate_settings();
                }
            }
            SliderId::BounceHeight => {
                let new_h = (3.0 + frac * 13.0).round().clamp(3.0, 16.0) as i32;
                if self.config.icon_bounce_height != new_h {
                    self.config.icon_bounce_height = new_h;
                    self.apply_taskbar_tick();
                    self.invalidate_settings();
                }
            }
        }
    }

    fn handle_hit_click(&mut self, region: HitRegion, mx: i32) -> DeferredModal {
        if !region.enabled {
            return DeferredModal::None;
        }
        match region.action {
            HitAction::Nav(tab) => {
                if let Some(ref mut ui) = self.settings {
                    ui.active_tab = tab;
                    ui.hovered = None;
                }
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::ScenePill(scene) => {
                if let Some(ref mut ui) = self.settings {
                    ui.selected_scene = scene;
                }
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::SceneEnableToggle => {
                let Some(scene) = self.settings.as_ref().map(|u| u.selected_scene) else {
                    return DeferredModal::None;
                };
                if scene != SceneKind::Desktop {
                    let (en, app) = self.config.scene_appearance(scene);
                    self.config.set_scene_appearance(scene, !en, app);
                    self.save_config();
                    self.apply_taskbar_tick();
                    self.invalidate_settings();
                }
            }
            HitAction::TaskbarStyleChip(st) => {
                let Some(scene) = self.settings.as_ref().map(|u| u.selected_scene) else {
                    return DeferredModal::None;
                };
                let (en, mut app) = self.config.scene_appearance(scene);
                app.style = st;
                Self::ensure_sensible_color_for_style(&mut app);
                self.config.set_scene_appearance(scene, en, app);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::ShowLineToggle => {
                let Some(scene) = self.settings.as_ref().map(|u| u.selected_scene) else {
                    return DeferredModal::None;
                };
                let (en, mut app) = self.config.scene_appearance(scene);
                app.show_line = !app.show_line;
                self.config.set_scene_appearance(scene, en, app);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::TaskbarColorPick => return DeferredModal::PickTaskbarColor,
            HitAction::TaskbarColorPreset(rgb) => {
                let Some(scene) = self.settings.as_ref().map(|u| u.selected_scene) else {
                    return DeferredModal::None;
                };
                let (en, mut app) = self.config.scene_appearance(scene);
                let alpha = if app.alpha() == 0 {
                    if app.style == TaskbarStyle::Opaque {
                        220
                    } else {
                        110
                    }
                } else {
                    app.alpha()
                };
                app.color = ((alpha as u32) << 24) | (rgb & 0x00FF_FFFF);
                self.config.set_scene_appearance(scene, en, app);
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::FlyoutPill(kind) => {
                if let Some(ref mut ui) = self.settings {
                    ui.selected_flyout = kind;
                }
                self.invalidate_settings();
            }
            HitAction::FlyoutEnableToggle => {
                let Some(kind) = self.settings.as_ref().map(|u| u.selected_flyout) else {
                    return DeferredModal::None;
                };
                let slot = self.config.flyouts.get_mut(kind);
                slot.enabled = !slot.enabled;
                self.sync_flyout_changes();
            }
            HitAction::FlyoutStyleChip(st) => {
                let Some(kind) = self.settings.as_ref().map(|u| u.selected_flyout) else {
                    return DeferredModal::None;
                };
                let mut rule = self.config.flyouts.get(kind);
                rule.style = st;
                Self::ensure_sensible_flyout_color(&mut rule);
                *self.config.flyouts.get_mut(kind) = rule;
                self.sync_flyout_changes();
            }
            HitAction::FlyoutApplyAll => {
                let Some(kind) = self.settings.as_ref().map(|u| u.selected_flyout) else {
                    return DeferredModal::None;
                };
                let tpl = self.config.flyouts.get(kind);
                self.config.flyouts.apply_style_to_all(tpl);
                self.save_config();
                self.write_flyout_snapshot(false);
                self.apply_taskbar_tick();
                self.set_toast(format!("✓ 已将「{}」外观同步至全部 5 个面板", kind.display_name()));
                self.invalidate_settings();
            }
            HitAction::FlyoutColorPick => return DeferredModal::PickFlyoutColor,
            HitAction::FlyoutColorPreset(rgb) => {
                let Some(kind) = self.settings.as_ref().map(|u| u.selected_flyout) else {
                    return DeferredModal::None;
                };
                let mut rule = self.config.flyouts.get(kind);
                let alpha = if rule.alpha() == 0 {
                    if rule.style == TaskbarStyle::Opaque {
                        210
                    } else {
                        60
                    }
                } else {
                    rule.alpha()
                };
                rule.color = ((alpha as u32) << 24) | (rgb & 0x00FF_FFFF);
                *self.config.flyouts.get_mut(kind) = rule;
                self.sync_flyout_changes();
            }
            HitAction::BounceEnableToggle => {
                self.config.icon_bounce_enabled = !self.config.icon_bounce_enabled;
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::IconHoverEffectChip(eff) => {
                self.config.icon_hover_effect = eff;
                self.save_config();
                self.apply_taskbar_tick();
                self.set_toast(format!("✓ 图标悬停动效已切换为「{}」", eff.display_name()));
                self.invalidate_settings();
            }
            HitAction::DynamicEnableToggle => {
                self.config.dynamic_rules_enabled = !self.config.dynamic_rules_enabled;
                self.save_config();
                self.apply_taskbar_tick();
                self.invalidate_settings();
            }
            HitAction::AutostartToggle => {
                let next = !autostart::is_enabled();
                autostart::set_enabled(next);
                self.set_toast(if next {
                    "✓ 已开启随 Windows 开机自启"
                } else {
                    "已关闭开机自动启动"
                });
                self.invalidate_settings();
            }
            HitAction::Slider(id) => {
                if let Some(ref mut ui) = self.settings {
                    ui.dragging_slider = Some((id, region.track_x, region.track_w));
                    unsafe {
                        let _ = SetCapture(ui.hwnd);
                    }
                }
                self.update_slider_from_x(id, mx, region.track_x, region.track_w);
            }
            HitAction::CleanConflict => return DeferredModal::CleanConflict,
            HitAction::ReconnectTap => {
                self.write_flyout_snapshot(false);
                trigger_win11_tap_injection(self.channel.clone(), true);
                self.force_reapply_ticks = 6;
                self.apply_taskbar_tick();
                self.set_toast("✓ 已触发重新挂载 XAML TAP");
                self.invalidate_settings();
            }
            HitAction::ResetDefault => {
                self.config = default_theme_aware_config();
                self.save_config();
                self.write_flyout_snapshot(false);
                self.apply_taskbar_tick();
                self.set_toast("✓ 已恢复为系统主题推荐默认配置");
                self.invalidate_settings();
            }
            HitAction::SaveConfig => {
                self.save_config();
                self.write_flyout_snapshot(false);
                self.apply_taskbar_tick();
                self.set_toast("✓ 配置已立即保存并同步");
                self.invalidate_settings();
            }
            HitAction::HideToTray => {
                if let Some(ref ui) = self.settings {
                    unsafe {
                        let _ = ShowWindow(ui.hwnd, SW_HIDE);
                    }
                }
            }
        }
        DeferredModal::None
    }

    fn prepare_color_picker(&self) -> Option<(HWND, SceneKind, u32, [COLORREF; 16])> {
        let ui = self.settings.as_ref()?;
        let (_, app) = self.config.scene_appearance(ui.selected_scene);
        Some((ui.hwnd, ui.selected_scene, app.to_colorref(), ui.custom_colors))
    }

    fn apply_picked_color(&mut self, scene: SceneKind, colorref: u32, cust: [COLORREF; 16]) {
        if let Some(ref mut ui) = self.settings {
            ui.custom_colors = cust;
        }
        let (enabled, mut app) = self.config.scene_appearance(scene);
        app.set_rgb_from_colorref(colorref);
        if app.alpha() == 0
            && matches!(
                app.style,
                TaskbarStyle::Acrylic
                    | TaskbarStyle::LiquidGlass
                    | TaskbarStyle::Blur
                    | TaskbarStyle::Opaque
            )
        {
            app.set_alpha(if app.style == TaskbarStyle::LiquidGlass {
                42
            } else {
                140
            });
        }
        self.config.set_scene_appearance(scene, enabled, app);
        self.save_config();
        self.apply_taskbar_tick();
        self.invalidate_settings();
    }

    fn prepare_flyout_color_picker(&self) -> Option<(HWND, FlyoutKind, u32, [COLORREF; 16])> {
        let ui = self.settings.as_ref()?;
        let rule = self.config.flyouts.get(ui.selected_flyout);
        Some((
            ui.hwnd,
            ui.selected_flyout,
            rule.to_colorref(),
            ui.custom_colors,
        ))
    }

    fn apply_picked_flyout_color(
        &mut self,
        kind: FlyoutKind,
        colorref: u32,
        cust: [COLORREF; 16],
    ) {
        if let Some(ref mut ui) = self.settings {
            ui.custom_colors = cust;
        }
        let mut rule = self.config.flyouts.get(kind);
        rule.set_rgb_from_colorref(colorref);
        if rule.alpha() == 0
            && matches!(
                rule.style,
                TaskbarStyle::Acrylic | TaskbarStyle::LiquidGlass | TaskbarStyle::Opaque
            )
        {
            rule.set_alpha(if rule.style == TaskbarStyle::Opaque {
                210
            } else if rule.style == TaskbarStyle::LiquidGlass {
                38
            } else {
                80
            });
        }
        *self.config.flyouts.get_mut(kind) = rule;
        self.sync_flyout_changes();
    }
}

fn process_exe_name_by_pid(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().map(|n| n.to_ascii_lowercase())
    }
}

fn default_theme_aware_config() -> AppConfig {
    let mut cfg = AppConfig::default();
    let light = is_system_light_theme();
    cfg.flyouts = FlyoutConfigs::default_for_theme(light);
    if light {
        let light_acrylic = Appearance {
            style: TaskbarStyle::Acrylic,
            color: 0x66_F3_F3_F3,
            show_line: false,
        };
        cfg.maximized.appearance = light_acrylic;
        cfg.start_menu.appearance = light_acrylic;
        cfg.search_menu.appearance = light_acrylic;
    }
    cfg
}

fn reapply_after_conflict_clean() {
    with_app(|app| {
        if app.is_win11 {
            app.write_flyout_snapshot(false);
            trigger_win11_tap_injection(app.channel.clone(), true);
        }
        app.force_reapply_ticks = 6;
        app.apply_taskbar_tick();
        app.refresh_conflict_cache(true);
        app.set_toast("✓ 冲突清理完成，已重新接管任务栏");
        app.invalidate_settings();
    });
}

fn show_msg_box(
    owner: HWND,
    title: &str,
    text: &str,
    flags: MESSAGEBOX_STYLE,
) -> MESSAGEBOX_RESULT {
    let w_title = to_wide_null(title);
    let w_text = to_wide_null(text);
    unsafe { MessageBoxW(owner, PCWSTR(w_text.as_ptr()), PCWSTR(w_title.as_ptr()), flags) }
}

fn run_clean_conflicts_flow(owner: HWND) {
    let report = conflict::scan_conflicts();
    let runtime_dir = tap_runtime_dir();
    let active_dll = format!("frostshell_tap_v{SHM_VERSION}.dll");

    if !report.has_any() {
        let res = conflict::clean_conflicts(&report, &runtime_dir, &active_dll);
        reapply_after_conflict_clean();
        let msg = format!(
            "未检测到同类任务栏冲突软件或冲突开机自启项。\n\n\
             • 已清理旧版运行期 DLL 缓存：{} 个\n\
             • 已重新同步并接管任务栏与系统面板。",
            res.cleaned_files
        );
        let _ = show_msg_box(
            owner,
            "FrostShell — 冲突检测结果",
            &msg,
            MB_OK | MB_ICONINFORMATION,
        );
        return;
    }

    if !report.has_actionable_conflicts() {
        let res = conflict::clean_conflicts(&report, &runtime_dir, &active_dll);
        reapply_after_conflict_clean();
        let dlls = report.explorer_dlls.join("、");
        let msg = format!(
            "未检测到正在运行的同类后台进程或冲突自启项，但发现资源管理器（explorer.exe）当前已加载第三方任务栏/壳层模块：\n\
             • {dlls}\n\n\
             已完成：\n\
             • 清理旧版运行期 DLL 缓存：{} 个\n\
             • 重新同步并接管任务栏与系统面板\n\n\
             提示：如果任务栏切换窗口后仍有异常，请在对应工具（如 Windhawk / ExplorerPatcher）中关闭任务栏 Mod，或重启一次资源管理器。",
            res.cleaned_files
        );
        let _ = show_msg_box(
            owner,
            "FrostShell — 冲突检测结果",
            &msg,
            MB_OK | MB_ICONWARNING,
        );
        return;
    }

    let mut prompt = String::from("检测到以下可能与 FrostShell 冲突的同类任务栏软件：\n\n");
    if !report.processes.is_empty() {
        prompt.push_str("【正在运行的进程】\n");
        for p in &report.processes {
            prompt.push_str(&format!("• {} (PID {}) — {}\n", p.exe_name, p.pid, p.label));
        }
        prompt.push('\n');
    }
    if !report.autostart_entries.is_empty() {
        prompt.push_str("【冲突开机自启项】\n");
        for a in &report.autostart_entries {
            prompt.push_str(&format!("• {} ({})\n", a.value_name, a.label));
        }
        prompt.push('\n');
    }
    if !report.explorer_dlls.is_empty() {
        prompt.push_str("【已注入资源管理器的第三方模块】\n");
        prompt.push_str(&format!("• {}\n\n", report.explorer_dlls.join("、")));
    }
    prompt.push_str("是否立即一键结束以上冲突进程、移除对应开机自启项，并清理旧版缓存后重新接管任务栏？");

    let choice = show_msg_box(
        owner,
        "FrostShell — 检测到同类任务栏软件冲突",
        &prompt,
        MB_YESNO | MB_ICONWARNING,
    );
    if choice != IDYES {
        return;
    }

    let res = conflict::clean_conflicts(&report, &runtime_dir, &active_dll);
    reapply_after_conflict_clean();

    let mut summary = format!(
        "冲突清理已完成：\n\n\
         • 已结束冲突进程：{} 个\n\
         • 已移除冲突开机自启项：{} 个\n\
         • 已清理旧版运行期 DLL 缓存：{} 个\n\
         • 已重新同步并接管任务栏与系统面板。",
        res.killed_procs, res.removed_runs, res.cleaned_files
    );

    let had_windhawk = report.processes.iter().any(|p| p.is_windhawk);
    if !report.explorer_dlls.is_empty() || had_windhawk {
        let extra = if !report.explorer_dlls.is_empty() {
            format!("（{}）", report.explorer_dlls.join("、"))
        } else {
            String::new()
        };
        summary.push_str(&format!(
            "\n\n提示：检测到已注入资源管理器的第三方模块{extra}。如任务栏仍偶发变白或恢复默认，请在对应软件中禁用任务栏 Mod 或在任务管理器中重启一次「Windows 资源管理器」。"
        ));
    }

    let _ = show_msg_box(
        owner,
        "FrostShell — 冲突清理完成",
        &summary,
        MB_OK | MB_ICONINFORMATION,
    );
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let custom_handled = with_app(|app| {
        if msg == app.wm_taskbar_created && app.wm_taskbar_created != 0 {
            app.add_tray_icon();
            if app.is_win11 {
                app.write_flyout_snapshot(false);
                trigger_win11_tap_injection(app.channel.clone(), true);
                SetTimer(app.host_hwnd, TIMER_TAP_RETRY, 2000, None);
            }
            app.apply_taskbar_tick();
            return true;
        }
        if msg == app.wm_show_settings && app.wm_show_settings != 0 {
            app.open_settings_window();
            return true;
        }
        false
    })
    .unwrap_or(false);

    if custom_handled {
        return LRESULT(0);
    }

    match msg {
        WM_TRAYICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            match ev {
                WM_RBUTTONUP => {
                    let menu_info =
                        with_app(|app| app.build_tray_menu().map(|m| (m, app.host_hwnd))).flatten();
                    if let Some((hmenu, host)) = menu_info {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = SetForegroundWindow(host);
                        let _ = TrackPopupMenu(
                            hmenu,
                            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                            pt.x,
                            pt.y,
                            0,
                            host,
                            None,
                        );
                        let _ = DestroyMenu(hmenu);
                    }
                }
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    with_app(|app| app.open_settings_window());
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = (wparam.0 & 0xFFFF) as usize;
            if cmd == IDM_CLEAN_CONFLICT {
                let owner = with_app(|app| {
                    app.settings
                        .as_ref()
                        .map(|s| s.hwnd)
                        .unwrap_or(app.host_hwnd)
                })
                .unwrap_or(hwnd);
                run_clean_conflicts_flow(owner);
            } else {
                with_app(|app| app.handle_tray_command(cmd));
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_POLL => {
                    EVENT_DIRTY.store(false, Ordering::Release);
                    with_app(|app| app.apply_taskbar_tick());
                }
                TIMER_TAP_RETRY => {
                    with_app(|app| {
                        if app.is_win11 {
                            app.write_flyout_snapshot(false);
                            trigger_win11_tap_injection(app.channel.clone(), false);
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_REFRESH_NOW => {
            EVENT_DIRTY.store(false, Ordering::Release);
            with_app(|app| app.apply_taskbar_tick());
            LRESULT(0)
        }
        WM_SCAN_ENDPOINTS => {
            let ime_hwnd_raw = wparam.0 as isize;
            with_app(|app| {
                if app.is_win11 && app.config.flyouts.input_switcher.is_active() {
                    trigger_input_switcher_fast_scan(app.channel.clone(), ime_hwnd_raw);
                }
            });
            LRESULT(0)
        }
        WM_ATTACH_ACTIVE_HOST => {
            let pid = wparam.0 as u32;
            with_app(|app| {
                if app.is_win11 && pid != 0 {
                    if let Some(exe) = process_exe_name_by_pid(pid) {
                        let should_attach = match exe.as_str() {
                            "shellexperiencehost.exe" => {
                                app.config.flyouts.notifications.is_active()
                                    || app.config.flyouts.control_center.is_active()
                            }
                            "shellhost.exe" => app.config.flyouts.control_center.is_active(),
                            "startmenuexperiencehost.exe" | "searchhost.exe" => {
                                app.config.flyouts.start_menu.is_active()
                            }
                            "textinputhost.exe" => app.config.flyouts.input_switcher.is_active(),
                            _ => false,
                        };
                        if should_attach {
                            trigger_active_host_tap_injection(app.channel.clone(), pid);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_ENDSESSION | WM_CLOSE => {
            with_app(|app| app.cleanup_on_exit());
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DESTROY => {
            with_app(|app| app.cleanup_on_exit());
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            if EVENT_DIRTY.swap(false, Ordering::AcqRel) {
                let _ = PostMessageW(hwnd, WM_REFRESH_NOW, WPARAM(0), LPARAM(0));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETTINGCHANGE => {
            let theme = FluentTheme::for_system(is_system_light_theme());
            apply_win11_window_chrome(hwnd, &theme);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_SWITCH_TAB => {
            let tab = match wparam.0 {
                1 => NavTab::Flyouts,
                2 => NavTab::General,
                _ => NavTab::Taskbar,
            };
            with_app(|app| {
                if let Some(ref mut ui) = app.settings {
                    ui.active_tab = tab;
                    ui.hovered = None;
                }
                app.invalidate_settings();
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;

            with_app(|app| {
                let theme = FluentTheme::for_system(is_system_light_theme());
                let auto_on = autostart::is_enabled();
                let s = app.channel.state();
                let tap_connected = s.tap_connected.load(Ordering::Acquire) != 0;
                let tap_bg_count = s.tap_bg_count.load(Ordering::Acquire);
                let tap_icon_count = s.tap_icon_count.load(Ordering::Acquire);
                let tap_last_hr = s.tap_last_hr.load(Ordering::Acquire);
                let tap_hosts = attached_flyout_host_count();

                let Some(ref mut ui) = app.settings else {
                    return;
                };
                if let Some((_, ts)) = ui.footer_toast {
                    if ts.elapsed().as_secs() >= 4 {
                        ui.footer_toast = None;
                    }
                }
                let toast_str = ui.footer_toast.as_ref().map(|(s, _)| s.as_str());
                let view = RenderView {
                    config: &app.config,
                    active_tab: ui.active_tab,
                    selected_scene: ui.selected_scene,
                    selected_flyout: ui.selected_flyout,
                    hovered: ui.hovered,
                    dragging_slider: ui.dragging_slider.map(|(id, _, _)| id),
                    autostart_on: auto_on,
                    is_win11: app.is_win11,
                    win_build: app.win_build,
                    tap_connected,
                    tap_bg_count,
                    tap_icon_count,
                    tap_hosts,
                    tap_last_hr,
                    conflict_exe: app.cached_conflict.as_deref(),
                    footer_toast: toast_str,
                    theme,
                };
                let new_hits = paint_fluent_window(hdc, w, h, ui.scale, &ui.fonts, &view);
                ui.hits = new_hits;
            });

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mx = (lparam.0 & 0xFFFF) as i16 as i32;
            let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;

            with_app(|app| {
                if let Some((id, tx, tw)) = app.settings.as_ref().and_then(|u| u.dragging_slider) {
                    app.update_slider_from_x(id, mx, tx, tw);
                    return;
                }
                let Some(ref mut ui) = app.settings else {
                    return;
                };
                if !ui.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    ui.tracking_mouse = true;
                }
                let new_hov = ui
                    .hits
                    .iter()
                    .rev()
                    .find(|r| r.enabled && r.contains(mx, my))
                    .map(|r| r.action);
                if new_hov != ui.hovered {
                    ui.hovered = new_hov;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            with_app(|app| {
                if let Some(ref mut ui) = app.settings {
                    ui.tracking_mouse = false;
                    if ui.hovered.is_some() {
                        ui.hovered = None;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == 1 {
                // HTCLIENT
                let hand = with_app(|app| {
                    app.settings
                        .as_ref()
                        .is_some_and(|u| u.hovered.is_some() || u.dragging_slider.is_some())
                })
                .unwrap_or(false);
                if let Ok(cur) = LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(cur);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let mx = (lparam.0 & 0xFFFF) as i16 as i32;
            let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;

            let modal = with_app(|app| {
                let hit = app
                    .settings
                    .as_ref()
                    .and_then(|u| u.hits.iter().rev().find(|r| r.contains(mx, my)).copied());
                if let Some(region) = hit {
                    app.handle_hit_click(region, mx)
                } else {
                    DeferredModal::None
                }
            })
            .unwrap_or(DeferredModal::None);

            match modal {
                DeferredModal::None => {}
                DeferredModal::CleanConflict => run_clean_conflicts_flow(hwnd),
                DeferredModal::PickTaskbarColor => {
                    if let Some((owner, scene, rgb, mut cust)) =
                        with_app(|app| app.prepare_color_picker()).flatten()
                    {
                        let mut cc = CHOOSECOLORW {
                            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
                            hwndOwner: owner,
                            rgbResult: COLORREF(rgb),
                            lpCustColors: cust.as_mut_ptr(),
                            Flags: CC_RGBINIT | CC_FULLOPEN,
                            ..Default::default()
                        };
                        if ChooseColorW(&mut cc).as_bool() {
                            with_app(|app| app.apply_picked_color(scene, cc.rgbResult.0, cust));
                        }
                    }
                }
                DeferredModal::PickFlyoutColor => {
                    if let Some((owner, kind, rgb, mut cust)) =
                        with_app(|app| app.prepare_flyout_color_picker()).flatten()
                    {
                        let mut cc = CHOOSECOLORW {
                            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
                            hwndOwner: owner,
                            rgbResult: COLORREF(rgb),
                            lpCustColors: cust.as_mut_ptr(),
                            Flags: CC_RGBINIT | CC_FULLOPEN,
                            ..Default::default()
                        };
                        if ChooseColorW(&mut cc).as_bool() {
                            with_app(|app| {
                                app.apply_picked_flyout_color(kind, cc.rgbResult.0, cust)
                            });
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|app| {
                let was_dragging = app
                    .settings
                    .as_mut()
                    .and_then(|u| u.dragging_slider.take())
                    .is_some();
                if was_dragging {
                    let _ = ReleaseCapture();
                    app.save_config();
                    app.write_flyout_snapshot(false);
                    app.invalidate_settings();
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_STATUS_UI {
                with_app(|app| {
                    app.refresh_conflict_cache(false);
                    app.invalidate_settings();
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_STATUS_UI);
            with_app(|app| {
                if let Some(mut ui) = app.settings.take() {
                    ui.fonts.destroy();
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
