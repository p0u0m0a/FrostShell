use crate::autostart;
use crate::conflict;
use crate::detector::{capture_system_snapshot, resolve_scene};
use crate::icon::create_app_icon;
use crate::taskbar::{
    apply_composition, attached_flyout_host_count, enumerate_taskbars, force_reapply_composition,
    get_windows_build, is_system_light_theme, is_windows_11, reset_input_switcher_gate,
    restore_all_taskbars, tap_runtime_dir, trigger_active_host_tap_injection,
    trigger_input_switcher_fast_scan, trigger_win11_tap_injection, write_flyout_state_file,
};
use frost_shared::{
    to_wide_null, AppConfig, Appearance, FlyoutConfigs, FlyoutKind, FlyoutRule, SceneKind,
    SharedStateChannel, TaskbarStyle, SHM_VERSION, XAML_BG_HIDE, XAML_BG_RESTORE, XAML_BG_SOLID,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HDC, HFONT,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE,
    FW_NORMAL, FW_SEMIBOLD, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
    TBS_AUTOTICKS, TBS_HORZ,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetSystemMetrics, IsWindowVisible, KillTimer, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
    SetTimer, SetWindowTextW, ShowWindow, TrackPopupMenu, TranslateMessage, BM_GETCHECK,
    BM_SETCHECK, BS_AUTOCHECKBOX, BS_GROUPBOX, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL,
    CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CW_USEDEFAULT, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, HICON, HMENU,
    IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_ENDSESSION, WM_HSCROLL, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WM_SETFONT,
    WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const TBM_GETPOS: u32 = 0x0400;
const TBM_SETPOS: u32 = 0x0405;
const TBM_SETRANGE: u32 = 0x0406;
const SS_LEFT_BITS: u32 = 0x0000;
const SS_SUNKEN_BITS: u32 = 0x1000;

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_REFRESH_NOW: u32 = WM_APP + 2;
const WM_SCAN_ENDPOINTS: u32 = WM_APP + 3;
const WM_ATTACH_ACTIVE_HOST: u32 = WM_APP + 4;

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

// 设置窗口控件 ID
const IDC_STATUS_LABEL: i32 = 3001;
const IDC_SCENE_COMBO: i32 = 3010;
const IDC_SCENE_ENABLE: i32 = 3011;
const IDC_STYLE_COMBO: i32 = 3012;
const IDC_COLOR_BTN: i32 = 3013;
const IDC_COLOR_PREVIEW: i32 = 3014;
const IDC_COLOR_HEX: i32 = 3015;
const IDC_ALPHA_SLIDER: i32 = 3016;
const IDC_ALPHA_VAL: i32 = 3017;
const IDC_SHOW_LINE: i32 = 3018;

const IDC_DYNAMIC_ENABLE: i32 = 3040;
const IDC_AUTOSTART_ENABLE: i32 = 3041;
const IDC_BOUNCE_ENABLE: i32 = 3042;
const IDC_BOUNCE_SLIDER: i32 = 3043;
const IDC_BOUNCE_VAL: i32 = 3044;

const IDC_FLYOUT_COMBO: i32 = 3060;
const IDC_FLYOUT_ENABLE: i32 = 3061;
const IDC_FLYOUT_STYLE_COMBO: i32 = 3062;
const IDC_FLYOUT_APPLY_ALL: i32 = 3063;
const IDC_FLYOUT_COLOR_PREVIEW: i32 = 3064;
const IDC_FLYOUT_COLOR_HEX: i32 = 3065;
const IDC_FLYOUT_COLOR_BTN: i32 = 3066;
const IDC_FLYOUT_ALPHA_SLIDER: i32 = 3067;
const IDC_FLYOUT_ALPHA_VAL: i32 = 3068;
const IDC_FLYOUT_BLUR_SLIDER: i32 = 3069;
const IDC_FLYOUT_BLUR_VAL: i32 = 3070;

const IDC_BTN_SAVE: i32 = 3050;
const IDC_BTN_RESET: i32 = 3051;
const IDC_BTN_RECONNECT_TAP: i32 = 3052;
const IDC_BTN_HIDE: i32 = 3053;
const IDC_BTN_CLEAN_CONFLICT: i32 = 3054;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

static EVENT_DIRTY: AtomicBool = AtomicBool::new(false);
static HOST_HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static SWATCH_HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static SWATCH_BRUSH_RAW: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_SWATCH_HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_SWATCH_BRUSH_RAW: AtomicIsize = AtomicIsize::new(0);

struct SettingsControls {
    hwnd: HWND,
    font_normal: HFONT,
    font_bold: HFONT,
    swatch_brush: HBRUSH,
    flyout_swatch_brush: HBRUSH,
    selected_scene: SceneKind,
    selected_flyout: FlyoutKind,
    custom_colors: [COLORREF; 16],

    status_label: HWND,
    scene_combo: HWND,
    scene_enable: HWND,
    style_combo: HWND,
    color_btn: HWND,
    color_preview: HWND,
    color_hex: HWND,
    alpha_slider: HWND,
    alpha_val: HWND,
    show_line: HWND,

    flyout_combo: HWND,
    flyout_enable: HWND,
    flyout_style_combo: HWND,
    flyout_color_btn: HWND,
    flyout_color_preview: HWND,
    flyout_color_hex: HWND,
    flyout_alpha_slider: HWND,
    flyout_alpha_val: HWND,
    flyout_blur_slider: HWND,
    flyout_blur_val: HWND,

    dynamic_enable: HWND,
    autostart_enable: HWND,
    bounce_enable: HWND,
    bounce_slider: HWND,
    bounce_val: HWND,
    syncing_ui: bool,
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
    settings: Option<SettingsControls>,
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
                // 不再限制固定窗口类名，任意前台切换都把 PID 交给 WM_ATTACH_ACTIVE_HOST 按进程名精准筛选，
                // 兼容 Win11 21H2 / 22H2 / 23H2 / 24H2 / 26H2 所有面板窗口类。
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
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }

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
            hbrBackground: HBRUSH((windows::Win32::Graphics::Gdi::COLOR_BTNFACE.0 + 1) as *mut _),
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

    // 清理退出：先销毁设置窗口再释放全局状态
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
            // 软件切换/最大化/开始菜单开关后连续 4 个周期（~600ms）巩固重绘，彻底压制 Win11 最大化渐变动画覆写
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
                TaskbarStyle::Opaque => (XAML_BG_SOLID, !app.show_line),
            };
            let flyout_specs = self.config.flyouts.to_wire_specs(is_system_light_theme());
            self.channel.update_xaml_appearance(
                bg_mode,
                app.color,
                hide_border,
                self.config.icon_bounce_enabled,
                self.config.icon_bounce_height,
                flyout_specs,
            );
            if burst_reapply || any_scene_changed {
                // 通知 XAML TAP 立即重申 BackgroundFill 透明，彻底对抗 Win11 最大化 VisualState 回写
                self.channel.force_notify();
            }
        }
    }

    fn save_config(&self) {
        let _ = self.config.save(&self.config_path);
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

    fn write_flyout_snapshot(&self, shutdown: bool) {
        if self.is_win11 {
            let specs = self.config.flyouts.to_wire_specs(is_system_light_theme());
            write_flyout_state_file(specs, shutdown);
        }
    }

    fn handle_tray_command(&mut self, cmd: usize) {
        match cmd {
            IDM_OPEN_SETTINGS => self.open_settings_window(),
            IDM_STYLE_CLEAR => {
                self.config.desktop.style = TaskbarStyle::Clear;
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
            }
            IDM_STYLE_ACRYLIC => {
                self.config.desktop.style = TaskbarStyle::Acrylic;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
            }
            IDM_STYLE_BLUR => {
                self.config.desktop.style = TaskbarStyle::Blur;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
            }
            IDM_STYLE_OPAQUE => {
                self.config.desktop.style = TaskbarStyle::Opaque;
                Self::ensure_sensible_color_for_style(&mut self.config.desktop);
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
            }
            IDM_STYLE_NORMAL => {
                self.config.desktop.style = TaskbarStyle::Normal;
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
            }
            IDM_TOGGLE_DYNAMIC => {
                self.config.dynamic_rules_enabled = !self.config.dynamic_rules_enabled;
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
            }
            IDM_TOGGLE_BOUNCE => {
                self.config.icon_bounce_enabled = !self.config.icon_bounce_enabled;
                self.save_config();
                self.apply_taskbar_tick();
                self.refresh_settings_ui();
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
                self.refresh_settings_ui();
            }
            IDM_REINJECT_TAP => {
                self.write_flyout_snapshot(false);
                trigger_win11_tap_injection(self.channel.clone(), true);
                self.force_reapply_ticks = 6;
                self.apply_taskbar_tick();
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
        self.refresh_settings_ui();
    }

    fn refresh_conflict_cache(&mut self, force: bool) {
        if force || self.last_conflict_check.elapsed().as_secs() >= 4 {
            self.cached_conflict = conflict::quick_running_conflict_label();
            self.last_conflict_check = std::time::Instant::now();
        }
    }

    fn status_summary(&self) -> String {
        if let Some(ref exe) = self.cached_conflict {
            return format!("⚠ 检测到冲突软件: {exe} — 请点击底部「清理冲突」");
        }
        let os_str = if self.is_win11 {
            format!("Win11 ({})", self.win_build)
        } else {
            format!("Win10 ({})", self.win_build)
        };
        let tap_str = if self.is_win11 {
            let s = self.channel.state();
            let hosts = attached_flyout_host_count();
            if s.tap_connected.load(Ordering::Acquire) != 0 {
                let bg = s.tap_bg_count.load(Ordering::Acquire);
                let ic = s.tap_icon_count.load(Ordering::Acquire);
                format!("TAP: 已挂载 (背景:{bg} 图标:{ic} 宿主:{hosts})")
            } else {
                let hr = s.tap_last_hr.load(Ordering::Acquire);
                if hr != 0 {
                    format!("TAP: 未连接 (0x{hr:08X})")
                } else {
                    "TAP: 等待挂载...".to_string()
                }
            }
        } else {
            "引擎: Win10 WCA (仅任务栏)".to_string()
        };
        let scene_label = if self.active_preview_scene().is_some() {
            format!("实时预览: {}", self.last_primary_scene.display_name())
        } else {
            format!("当前: {}", self.last_primary_scene.display_name())
        };
        format!("{os_str}  |  {tap_str}  |  {scene_label}")
    }

    fn open_settings_window(&mut self) {
        if let Some(ref s) = self.settings {
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_SHOW);
                let _ = ShowWindow(s.hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(s.hwnd);
            }
            self.refresh_settings_ui();
            return;
        }

        let hinstance: HINSTANCE =
            unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into() };
        let cls = to_wide_null("FrostShellSettings");
        let title = to_wide_null("FrostShell 霜壳 — 任务栏与系统面板美化");

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                540,
                425,
                None,
                None,
                hinstance,
                None,
            )
            .expect("Failed to create settings window")
        };

        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let sc = |v: i32| ((v as f32) * scale).round() as i32;

        let win_w = sc(540);
        let win_h = sc(654);
        unsafe {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            let _ = windows::Win32::UI::WindowsAndMessaging::MoveWindow(
                hwnd,
                (sw - win_w) / 2,
                (sh - win_h) / 2,
                win_w,
                win_h,
                false,
            );
        }

        let font_name = to_wide_null("Microsoft YaHei UI");
        let make_font = |pt: i32, weight: i32| unsafe {
            let height = -((pt as f32 * dpi as f32 / 72.0).round() as i32);
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(font_name.as_ptr()),
            )
        };
        let font_normal = make_font(9, FW_NORMAL.0 as i32);
        let font_bold = make_font(9, FW_SEMIBOLD.0 as i32);

        let create_ctrl =
            |class: &str, text: &str, style_bits: u32, x: i32, y: i32, w: i32, h: i32, id: i32, bold: bool| -> HWND {
                let c = to_wide_null(class);
                let t = to_wide_null(text);
                unsafe {
                    let child = CreateWindowExW(
                        Default::default(),
                        PCWSTR(c.as_ptr()),
                        PCWSTR(t.as_ptr()),
                        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style_bits),
                        sc(x),
                        sc(y),
                        sc(w),
                        sc(h),
                        hwnd,
                        HMENU(id as isize as *mut _),
                        hinstance,
                        None,
                    )
                    .unwrap_or_default();
                    let f = if bold { font_bold } else { font_normal };
                    SendMessageW(child, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
                    child
                }
            };

        let base = WS_CHILD.0 | WS_VISIBLE.0;

        // 顶部状态栏
        let status_label = create_ctrl(
            "STATIC",
            &self.status_summary(),
            base | SS_LEFT_BITS | SS_SUNKEN_BITS,
            16,
            12,
            492,
            26,
            IDC_STATUS_LABEL,
            false,
        );

        // 分组 1：任务栏场景外观规则
        let _ = create_ctrl(
            "BUTTON",
            " 任务栏场景外观规则 ",
            base | BS_GROUPBOX as u32,
            16,
            46,
            492,
            196,
            0,
            true,
        );

        let _ = create_ctrl(
            "STATIC",
            "编辑场景：",
            base | SS_LEFT_BITS,
            32,
            74,
            80,
            22,
            0,
            false,
        );
        let scene_combo = create_ctrl(
            "COMBOBOX",
            "",
            base | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
            116,
            70,
            220,
            180,
            IDC_SCENE_COMBO,
            false,
        );
        for scene in SceneKind::ALL {
            let w = to_wide_null(scene.display_name());
            unsafe {
                SendMessageW(
                    scene_combo,
                    CB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(w.as_ptr() as isize),
                );
            }
        }

        let scene_enable = create_ctrl(
            "BUTTON",
            "启用此场景规则",
            base | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            352,
            72,
            144,
            22,
            IDC_SCENE_ENABLE,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "透明样式：",
            base | SS_LEFT_BITS,
            32,
            108,
            80,
            22,
            0,
            false,
        );
        let style_combo = create_ctrl(
            "COMBOBOX",
            "",
            base | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
            116,
            104,
            220,
            160,
            IDC_STYLE_COMBO,
            false,
        );
        for st in TaskbarStyle::ALL {
            let w = to_wide_null(st.display_name());
            unsafe {
                SendMessageW(
                    style_combo,
                    CB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(w.as_ptr() as isize),
                );
            }
        }

        let show_line = create_ctrl(
            "BUTTON",
            "显示顶部边框细线",
            base | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            352,
            106,
            144,
            22,
            IDC_SHOW_LINE,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "混合颜色：",
            base | SS_LEFT_BITS,
            32,
            144,
            80,
            22,
            0,
            false,
        );
        let color_preview = create_ctrl(
            "STATIC",
            "",
            base | SS_SUNKEN_BITS,
            116,
            141,
            48,
            24,
            IDC_COLOR_PREVIEW,
            false,
        );
        let color_hex = create_ctrl(
            "STATIC",
            "#000000",
            base | SS_LEFT_BITS,
            174,
            144,
            82,
            22,
            IDC_COLOR_HEX,
            false,
        );
        let color_btn = create_ctrl(
            "BUTTON",
            "选择颜色...",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            262,
            139,
            96,
            28,
            IDC_COLOR_BTN,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "不透明度：",
            base | SS_LEFT_BITS,
            32,
            180,
            80,
            22,
            0,
            false,
        );
        let alpha_slider = create_ctrl(
            "msctls_trackbar32",
            "",
            base | WS_TABSTOP.0 | TBS_HORZ | TBS_AUTOTICKS,
            112,
            175,
            270,
            28,
            IDC_ALPHA_SLIDER,
            false,
        );
        let alpha_val = create_ctrl(
            "STATIC",
            "0 (0%)",
            base | SS_LEFT_BITS,
            392,
            180,
            100,
            22,
            IDC_ALPHA_VAL,
            false,
        );
        let _ = create_ctrl(
            "STATIC",
            "提示：完全透明与毛玻璃无需颜色；亚克力与纯色支持任意颜色与不透明度。",
            base | SS_LEFT_BITS,
            32,
            214,
            465,
            20,
            0,
            false,
        );

        // 分组 2：系统面板外观定制（5 处独立，与任务栏一致的完整自定义体验）
        let _ = create_ctrl(
            "BUTTON",
            " 系统面板外观定制（5 处独立） ",
            base | BS_GROUPBOX as u32,
            16,
            252,
            492,
            206,
            0,
            true,
        );
        let _ = create_ctrl(
            "STATIC",
            "编辑面板：",
            base | SS_LEFT_BITS,
            32,
            280,
            80,
            22,
            0,
            false,
        );
        let flyout_combo = create_ctrl(
            "COMBOBOX",
            "",
            base | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
            116,
            276,
            220,
            180,
            IDC_FLYOUT_COMBO,
            false,
        );
        for kind in FlyoutKind::ALL {
            let w = to_wide_null(kind.display_name());
            unsafe {
                SendMessageW(
                    flyout_combo,
                    CB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(w.as_ptr() as isize),
                );
            }
        }
        let flyout_enable = create_ctrl(
            "BUTTON",
            "启用此面板美化",
            base | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            352,
            278,
            144,
            22,
            IDC_FLYOUT_ENABLE,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "面板样式：",
            base | SS_LEFT_BITS,
            32,
            314,
            80,
            22,
            0,
            false,
        );
        let flyout_style_combo = create_ctrl(
            "COMBOBOX",
            "",
            base | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
            116,
            310,
            220,
            160,
            IDC_FLYOUT_STYLE_COMBO,
            false,
        );
        for st in TaskbarStyle::ALL {
            let w = to_wide_null(st.display_name());
            unsafe {
                SendMessageW(
                    flyout_style_combo,
                    CB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(w.as_ptr() as isize),
                );
            }
        }
        let _ = create_ctrl(
            "BUTTON",
            "同步到全部面板",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            352,
            308,
            140,
            28,
            IDC_FLYOUT_APPLY_ALL,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "混合颜色：",
            base | SS_LEFT_BITS,
            32,
            350,
            80,
            22,
            0,
            false,
        );
        let flyout_color_preview = create_ctrl(
            "STATIC",
            "",
            base | SS_SUNKEN_BITS,
            116,
            347,
            48,
            24,
            IDC_FLYOUT_COLOR_PREVIEW,
            false,
        );
        let flyout_color_hex = create_ctrl(
            "STATIC",
            "#E6E6E6",
            base | SS_LEFT_BITS,
            174,
            350,
            82,
            22,
            IDC_FLYOUT_COLOR_HEX,
            false,
        );
        let flyout_color_btn = create_ctrl(
            "BUTTON",
            "选择颜色...",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            262,
            345,
            96,
            28,
            IDC_FLYOUT_COLOR_BTN,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "不透明度：",
            base | SS_LEFT_BITS,
            32,
            386,
            80,
            22,
            0,
            false,
        );
        let flyout_alpha_slider = create_ctrl(
            "msctls_trackbar32",
            "",
            base | WS_TABSTOP.0 | TBS_HORZ | TBS_AUTOTICKS,
            112,
            381,
            270,
            28,
            IDC_FLYOUT_ALPHA_SLIDER,
            false,
        );
        let flyout_alpha_val = create_ctrl(
            "STATIC",
            "45 (18%)",
            base | SS_LEFT_BITS,
            392,
            386,
            100,
            22,
            IDC_FLYOUT_ALPHA_VAL,
            false,
        );

        let _ = create_ctrl(
            "STATIC",
            "模糊强度：",
            base | SS_LEFT_BITS,
            32,
            422,
            80,
            22,
            0,
            false,
        );
        let flyout_blur_slider = create_ctrl(
            "msctls_trackbar32",
            "",
            base | WS_TABSTOP.0 | TBS_HORZ | TBS_AUTOTICKS,
            112,
            417,
            270,
            28,
            IDC_FLYOUT_BLUR_SLIDER,
            false,
        );
        let flyout_blur_val = create_ctrl(
            "STATIC",
            "20 px",
            base | SS_LEFT_BITS,
            392,
            422,
            100,
            22,
            IDC_FLYOUT_BLUR_VAL,
            false,
        );

        // 分组 3：常规与交互动效
        let _ = create_ctrl(
            "BUTTON",
            " 常规与交互动效 ",
            base | BS_GROUPBOX as u32,
            16,
            468,
            492,
            90,
            0,
            true,
        );
        let bounce_enable = create_ctrl(
            "BUTTON",
            "鼠标悬停图标弹跳动画",
            base | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            32,
            494,
            195,
            22,
            IDC_BOUNCE_ENABLE,
            false,
        );
        let _ = create_ctrl(
            "STATIC",
            "弹跳高度：",
            base | SS_LEFT_BITS,
            234,
            496,
            72,
            22,
            0,
            false,
        );
        let bounce_slider = create_ctrl(
            "msctls_trackbar32",
            "",
            base | WS_TABSTOP.0 | TBS_HORZ | TBS_AUTOTICKS,
            306,
            490,
            132,
            28,
            IDC_BOUNCE_SLIDER,
            false,
        );
        let bounce_val = create_ctrl(
            "STATIC",
            "8 px",
            base | SS_LEFT_BITS,
            444,
            496,
            52,
            22,
            IDC_BOUNCE_VAL,
            false,
        );

        let dynamic_enable = create_ctrl(
            "BUTTON",
            "启用动态场景自动切换",
            base | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            32,
            526,
            210,
            22,
            IDC_DYNAMIC_ENABLE,
            false,
        );
        let autostart_enable = create_ctrl(
            "BUTTON",
            "随 Windows 开机自动启动",
            base | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            258,
            526,
            220,
            22,
            IDC_AUTOSTART_ENABLE,
            false,
        );

        // 底部按钮行（5 个按钮精准对齐 x=16..508）
        let _ = create_ctrl(
            "BUTTON",
            "保存配置",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            16,
            570,
            82,
            32,
            IDC_BTN_SAVE,
            true,
        );
        let _ = create_ctrl(
            "BUTTON",
            "恢复默认",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            106,
            570,
            82,
            32,
            IDC_BTN_RESET,
            false,
        );
        let _ = create_ctrl(
            "BUTTON",
            "清理冲突",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            196,
            570,
            92,
            32,
            IDC_BTN_CLEAN_CONFLICT,
            false,
        );
        let _ = create_ctrl(
            "BUTTON",
            "重连 TAP",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            296,
            570,
            102,
            32,
            IDC_BTN_RECONNECT_TAP,
            false,
        );
        let _ = create_ctrl(
            "BUTTON",
            "隐藏托盘",
            base | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            406,
            570,
            102,
            32,
            IDC_BTN_HIDE,
            false,
        );

        unsafe {
            SendMessageW(
                alpha_slider,
                TBM_SETRANGE,
                WPARAM(1),
                LPARAM((255 << 16) as isize),
            );
            SendMessageW(
                flyout_alpha_slider,
                TBM_SETRANGE,
                WPARAM(1),
                LPARAM((255 << 16) as isize),
            );
            SendMessageW(
                flyout_blur_slider,
                TBM_SETRANGE,
                WPARAM(1),
                LPARAM(((40 << 16) | 4) as isize),
            );
            SendMessageW(
                bounce_slider,
                TBM_SETRANGE,
                WPARAM(1),
                LPARAM(((16 << 16) | 3) as isize),
            );
        }

        let init_color = COLORREF(self.config.desktop.to_colorref());
        let swatch_brush = unsafe { CreateSolidBrush(init_color) };
        SWATCH_HWND_RAW.store(color_preview.0 as isize, Ordering::Release);
        SWATCH_BRUSH_RAW.store(swatch_brush.0 as isize, Ordering::Release);

        let init_fly_color = COLORREF(self.config.flyouts.overflow.to_colorref());
        let flyout_swatch_brush = unsafe { CreateSolidBrush(init_fly_color) };
        FLYOUT_SWATCH_HWND_RAW.store(flyout_color_preview.0 as isize, Ordering::Release);
        FLYOUT_SWATCH_BRUSH_RAW.store(flyout_swatch_brush.0 as isize, Ordering::Release);

        let ctrls = SettingsControls {
            hwnd,
            font_normal,
            font_bold,
            swatch_brush,
            flyout_swatch_brush,
            selected_scene: SceneKind::Desktop,
            selected_flyout: FlyoutKind::Overflow,
            custom_colors: [COLORREF(0x0020_2020); 16],
            status_label,
            scene_combo,
            scene_enable,
            style_combo,
            color_btn,
            color_preview,
            color_hex,
            alpha_slider,
            alpha_val,
            show_line,
            flyout_combo,
            flyout_enable,
            flyout_style_combo,
            flyout_color_btn,
            flyout_color_preview,
            flyout_color_hex,
            flyout_alpha_slider,
            flyout_alpha_val,
            flyout_blur_slider,
            flyout_blur_val,
            dynamic_enable,
            autostart_enable,
            bounce_enable,
            bounce_slider,
            bounce_val,
            syncing_ui: false,
        };

        self.settings = Some(ctrls);
        self.refresh_settings_ui();

        unsafe {
            SetTimer(hwnd, TIMER_STATUS_UI, 800, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }

    fn refresh_settings_ui(&mut self) {
        let status_text = self.status_summary();
        let auto_on = autostart::is_enabled();
        let cfg = self.config.clone();

        let Some(ref mut ui) = self.settings else {
            return;
        };
        ui.syncing_ui = true;

        let (enabled, app) = cfg.scene_appearance(ui.selected_scene);

        unsafe {
            set_text(ui.status_label, &status_text);
            let scene_idx = SceneKind::ALL
                .iter()
                .position(|&s| s == ui.selected_scene)
                .unwrap_or(0);
            SendMessageW(ui.scene_combo, CB_SETCURSEL, WPARAM(scene_idx), LPARAM(0));

            SendMessageW(
                ui.scene_enable,
                BM_SETCHECK,
                WPARAM(if enabled { BST_CHECKED } else { BST_UNCHECKED }),
                LPARAM(0),
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.scene_enable,
                ui.selected_scene != SceneKind::Desktop,
            );

            SendMessageW(
                ui.style_combo,
                CB_SETCURSEL,
                WPARAM(app.style.to_index()),
                LPARAM(0),
            );
            SendMessageW(
                ui.show_line,
                BM_SETCHECK,
                WPARAM(if app.show_line {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                }),
                LPARAM(0),
            );

            let new_brush = CreateSolidBrush(COLORREF(app.to_colorref()));
            SWATCH_BRUSH_RAW.store(new_brush.0 as isize, Ordering::Release);
            if !ui.swatch_brush.is_invalid() {
                let _ = DeleteObject(ui.swatch_brush);
            }
            ui.swatch_brush = new_brush;
            let _ = InvalidateRect(ui.color_preview, None, true);
            set_text(
                ui.color_hex,
                &format!("#{:02X}{:02X}{:02X}", app.red(), app.green(), app.blue()),
            );

            let alpha = app.alpha() as isize;
            SendMessageW(ui.alpha_slider, TBM_SETPOS, WPARAM(1), LPARAM(alpha));
            let pct = ((alpha as f32 / 255.0) * 100.0).round() as u32;
            set_text(ui.alpha_val, &format!("{alpha} ({pct}%)"));

            let uses_color = matches!(app.style, TaskbarStyle::Acrylic | TaskbarStyle::Opaque);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.color_btn,
                uses_color,
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.alpha_slider,
                uses_color,
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.show_line,
                app.style != TaskbarStyle::Normal,
            );

            SendMessageW(
                ui.bounce_enable,
                BM_SETCHECK,
                WPARAM(if cfg.icon_bounce_enabled {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                }),
                LPARAM(0),
            );
            let bh = cfg.icon_bounce_height.clamp(3, 16);
            SendMessageW(ui.bounce_slider, TBM_SETPOS, WPARAM(1), LPARAM(bh as isize));
            set_text(ui.bounce_val, &format!("{bh} px"));
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.bounce_slider,
                cfg.icon_bounce_enabled,
            );

            // 分组 2：同步当前选中系统面板的独立外观配置
            let fly_rule = cfg.flyouts.get(ui.selected_flyout);
            SendMessageW(
                ui.flyout_combo,
                CB_SETCURSEL,
                WPARAM(ui.selected_flyout.to_index()),
                LPARAM(0),
            );
            SendMessageW(
                ui.flyout_enable,
                BM_SETCHECK,
                WPARAM(if fly_rule.enabled {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                }),
                LPARAM(0),
            );
            SendMessageW(
                ui.flyout_style_combo,
                CB_SETCURSEL,
                WPARAM(fly_rule.style.to_index()),
                LPARAM(0),
            );

            let new_fly_brush = CreateSolidBrush(COLORREF(fly_rule.to_colorref()));
            FLYOUT_SWATCH_BRUSH_RAW.store(new_fly_brush.0 as isize, Ordering::Release);
            if !ui.flyout_swatch_brush.is_invalid() {
                let _ = DeleteObject(ui.flyout_swatch_brush);
            }
            ui.flyout_swatch_brush = new_fly_brush;
            let _ = InvalidateRect(ui.flyout_color_preview, None, true);
            set_text(
                ui.flyout_color_hex,
                &format!(
                    "#{:02X}{:02X}{:02X}",
                    fly_rule.red(),
                    fly_rule.green(),
                    fly_rule.blue()
                ),
            );

            let fly_alpha = fly_rule.alpha() as isize;
            SendMessageW(
                ui.flyout_alpha_slider,
                TBM_SETPOS,
                WPARAM(1),
                LPARAM(fly_alpha),
            );
            let fpct = ((fly_alpha as f32 / 255.0) * 100.0).round() as u32;
            set_text(ui.flyout_alpha_val, &format!("{fly_alpha} ({fpct}%)"));

            let fly_blur = fly_rule.blur_radius.clamp(4, 40) as isize;
            SendMessageW(
                ui.flyout_blur_slider,
                TBM_SETPOS,
                WPARAM(1),
                LPARAM(fly_blur),
            );
            set_text(ui.flyout_blur_val, &format!("{fly_blur} px"));

            let fly_uses_color =
                matches!(fly_rule.style, TaskbarStyle::Acrylic | TaskbarStyle::Opaque);
            let fly_uses_blur =
                matches!(fly_rule.style, TaskbarStyle::Blur | TaskbarStyle::Acrylic);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.flyout_color_btn,
                fly_uses_color,
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.flyout_alpha_slider,
                fly_uses_color,
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.flyout_blur_slider,
                fly_uses_blur,
            );

            SendMessageW(
                ui.dynamic_enable,
                BM_SETCHECK,
                WPARAM(if cfg.dynamic_rules_enabled {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                }),
                LPARAM(0),
            );
            SendMessageW(
                ui.autostart_enable,
                BM_SETCHECK,
                WPARAM(if auto_on { BST_CHECKED } else { BST_UNCHECKED }),
                LPARAM(0),
            );
        }

        ui.syncing_ui = false;
    }

    fn pull_controls_to_config(
        &mut self,
        taskbar_style_just_changed: bool,
        flyout_style_just_changed: bool,
    ) {
        let Some(ref ui) = self.settings else {
            return;
        };
        if ui.syncing_ui {
            return;
        }

        let scene = ui.selected_scene;
        let (_, mut app) = self.config.scene_appearance(scene);
        let fly_kind = ui.selected_flyout;
        let mut fly_rule = self.config.flyouts.get(fly_kind);

        unsafe {
            let is_chk = |h: HWND| {
                SendMessageW(h, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as usize == BST_CHECKED
            };

            let scene_en = is_chk(ui.scene_enable);
            let style_idx = SendMessageW(ui.style_combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            if style_idx >= 0 {
                app.style = TaskbarStyle::from_index(style_idx as usize);
            }
            app.show_line = is_chk(ui.show_line);

            let alpha = SendMessageW(ui.alpha_slider, TBM_GETPOS, WPARAM(0), LPARAM(0))
                .0
                .clamp(0, 255) as u8;
            app.set_alpha(alpha);

            if taskbar_style_just_changed {
                Self::ensure_sensible_color_for_style(&mut app);
            }

            let shown_alpha = app.alpha();
            let pct = ((shown_alpha as f32 / 255.0) * 100.0).round() as u32;
            set_text(ui.alpha_val, &format!("{shown_alpha} ({pct}%)"));
            self.config.set_scene_appearance(scene, scene_en, app);

            // 分组 2：系统面板独立外观配置
            fly_rule.enabled = is_chk(ui.flyout_enable);
            let fly_style_idx =
                SendMessageW(ui.flyout_style_combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            if fly_style_idx >= 0 {
                fly_rule.style = TaskbarStyle::from_index(fly_style_idx as usize);
            }
            let fly_alpha = SendMessageW(ui.flyout_alpha_slider, TBM_GETPOS, WPARAM(0), LPARAM(0))
                .0
                .clamp(0, 255) as u8;
            fly_rule.set_alpha(fly_alpha);
            let fly_blur = SendMessageW(ui.flyout_blur_slider, TBM_GETPOS, WPARAM(0), LPARAM(0))
                .0
                .clamp(4, 40) as u8;
            fly_rule.blur_radius = fly_blur;

            if flyout_style_just_changed {
                Self::ensure_sensible_flyout_color(&mut fly_rule);
            }

            let shown_fly_alpha = fly_rule.alpha();
            let fpct = ((shown_fly_alpha as f32 / 255.0) * 100.0).round() as u32;
            set_text(
                ui.flyout_alpha_val,
                &format!("{shown_fly_alpha} ({fpct}%)"),
            );
            set_text(ui.flyout_blur_val, &format!("{} px", fly_rule.blur_radius));
            *self.config.flyouts.get_mut(fly_kind) = fly_rule;

            let fly_uses_color =
                matches!(fly_rule.style, TaskbarStyle::Acrylic | TaskbarStyle::Opaque);
            let fly_uses_blur =
                matches!(fly_rule.style, TaskbarStyle::Blur | TaskbarStyle::Acrylic);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.flyout_color_btn,
                fly_uses_color,
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.flyout_alpha_slider,
                fly_uses_color,
            );
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.flyout_blur_slider,
                fly_uses_blur,
            );

            // 分组 3：常规与动效
            self.config.icon_bounce_enabled = is_chk(ui.bounce_enable);
            let bh = SendMessageW(ui.bounce_slider, TBM_GETPOS, WPARAM(0), LPARAM(0))
                .0
                .clamp(3, 16) as i32;
            self.config.icon_bounce_height = bh;
            set_text(ui.bounce_val, &format!("{bh} px"));
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                ui.bounce_slider,
                self.config.icon_bounce_enabled,
            );

            self.config.dynamic_rules_enabled = is_chk(ui.dynamic_enable);
        }

        self.save_config();
        self.write_flyout_snapshot(false);
        self.apply_taskbar_tick();
        if taskbar_style_just_changed || flyout_style_just_changed {
            self.refresh_settings_ui();
        }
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
                TaskbarStyle::Acrylic | TaskbarStyle::Blur | TaskbarStyle::Opaque
            )
        {
            app.set_alpha(140);
        }
        self.config.set_scene_appearance(scene, enabled, app);
        self.save_config();
        self.apply_taskbar_tick();
        self.refresh_settings_ui();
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
            && matches!(rule.style, TaskbarStyle::Acrylic | TaskbarStyle::Opaque)
        {
            rule.set_alpha(if rule.style == TaskbarStyle::Opaque {
                210
            } else {
                80
            });
        }
        *self.config.flyouts.get_mut(kind) = rule;
        self.save_config();
        self.write_flyout_snapshot(false);
        self.apply_taskbar_tick();
        self.refresh_settings_ui();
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
        app.refresh_settings_ui();
    });
}

fn show_msg_box(owner: HWND, title: &str, text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_RESULT {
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

unsafe fn set_text(hwnd: HWND, text: &str) {
    let w = to_wide_null(text);
    let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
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
                    // 仅对当前活跃前台的 UWP 宿主按需挂载，绝不触碰 PLM 挂起态进程；
                    // 兼容 Win11 22H2/23H2（控制中心与通知中心同在 ShellExperienceHost.exe）及 24H2/26H2。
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
        WM_CTLCOLORSTATIC => {
            let swatch_hwnd = SWATCH_HWND_RAW.load(Ordering::Acquire);
            let swatch_brush = SWATCH_BRUSH_RAW.load(Ordering::Acquire);
            if swatch_hwnd != 0 && swatch_brush != 0 && lparam.0 == swatch_hwnd {
                let _ = HDC(wparam.0 as *mut _);
                return LRESULT(swatch_brush);
            }
            let fly_hwnd = FLYOUT_SWATCH_HWND_RAW.load(Ordering::Acquire);
            let fly_brush = FLYOUT_SWATCH_BRUSH_RAW.load(Ordering::Acquire);
            if fly_hwnd != 0 && fly_brush != 0 && lparam.0 == fly_hwnd {
                let _ = HDC(wparam.0 as *mut _);
                return LRESULT(fly_brush);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_HSCROLL => {
            with_app(|app| app.pull_controls_to_config(false, false));
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;

            with_app(|app| match id {
                IDC_SCENE_COMBO if code == CBN_SELCHANGE => {
                    if let Some(ref mut ui) = app.settings {
                        let idx = SendMessageW(ui.scene_combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                        if idx >= 0 {
                            ui.selected_scene = SceneKind::from_index(idx as usize);
                        }
                    }
                    app.refresh_settings_ui();
                }
                IDC_STYLE_COMBO if code == CBN_SELCHANGE => {
                    app.pull_controls_to_config(true, false);
                }
                IDC_FLYOUT_COMBO if code == CBN_SELCHANGE => {
                    if let Some(ref mut ui) = app.settings {
                        let idx =
                            SendMessageW(ui.flyout_combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                        if idx >= 0 {
                            ui.selected_flyout = FlyoutKind::from_index(idx as usize);
                        }
                    }
                    app.refresh_settings_ui();
                }
                IDC_FLYOUT_STYLE_COMBO if code == CBN_SELCHANGE => {
                    app.pull_controls_to_config(false, true);
                }
                IDC_FLYOUT_APPLY_ALL => {
                    app.pull_controls_to_config(false, false);
                    if let Some(kind) = app.settings.as_ref().map(|u| u.selected_flyout) {
                        let tpl = app.config.flyouts.get(kind);
                        app.config.flyouts.apply_style_to_all(tpl);
                        app.save_config();
                        app.write_flyout_snapshot(false);
                        app.apply_taskbar_tick();
                        app.refresh_settings_ui();
                        if let Some(ref ui) = app.settings {
                            set_text(
                                ui.status_label,
                                &format!(
                                    "已将「{}」的外观同步至全部 5 个系统面板",
                                    kind.display_name()
                                ),
                            );
                        }
                    }
                }
                IDC_SCENE_ENABLE
                | IDC_SHOW_LINE
                | IDC_FLYOUT_ENABLE
                | IDC_DYNAMIC_ENABLE
                | IDC_BOUNCE_ENABLE => {
                    app.pull_controls_to_config(false, false);
                }
                IDC_AUTOSTART_ENABLE => {
                    if let Some(ref ui) = app.settings {
                        let checked =
                            SendMessageW(ui.autostart_enable, BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                                as usize
                                == BST_CHECKED;
                        autostart::set_enabled(checked);
                    }
                }
                IDC_COLOR_BTN | IDC_FLYOUT_COLOR_BTN => {}
                IDC_BTN_SAVE => {
                    app.pull_controls_to_config(false, false);
                    app.save_config();
                    if let Some(ref ui) = app.settings {
                        set_text(
                            ui.status_label,
                            &format!("配置已保存至 {}", app.config_path.display()),
                        );
                    }
                }
                IDC_BTN_RESET => {
                    app.config = default_theme_aware_config();
                    app.save_config();
                    app.write_flyout_snapshot(false);
                    app.apply_taskbar_tick();
                    app.refresh_settings_ui();
                }
                IDC_BTN_RECONNECT_TAP => {
                    app.write_flyout_snapshot(false);
                    trigger_win11_tap_injection(app.channel.clone(), true);
                    app.force_reapply_ticks = 6;
                    app.apply_taskbar_tick();
                    app.refresh_settings_ui();
                }
                IDC_BTN_CLEAN_CONFLICT => {}
                IDC_BTN_HIDE => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => {}
            });

            if id == IDC_BTN_CLEAN_CONFLICT {
                run_clean_conflicts_flow(hwnd);
            }

            if id == IDC_COLOR_BTN {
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

            if id == IDC_FLYOUT_COLOR_BTN {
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
                        with_app(|app| app.apply_picked_flyout_color(kind, cc.rgbResult.0, cust));
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_STATUS_UI {
                with_app(|app| {
                    app.refresh_conflict_cache(false);
                    let status = app.status_summary();
                    if let Some(ref ui) = app.settings {
                        set_text(ui.status_label, &status);
                    }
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
            SWATCH_HWND_RAW.store(0, Ordering::Release);
            SWATCH_BRUSH_RAW.store(0, Ordering::Release);
            FLYOUT_SWATCH_HWND_RAW.store(0, Ordering::Release);
            FLYOUT_SWATCH_BRUSH_RAW.store(0, Ordering::Release);
            with_app(|app| {
                if let Some(ui) = app.settings.take() {
                    let _ = DeleteObject(ui.font_normal);
                    let _ = DeleteObject(ui.font_bold);
                    let _ = DeleteObject(ui.swatch_brush);
                    let _ = DeleteObject(ui.flyout_swatch_brush);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
