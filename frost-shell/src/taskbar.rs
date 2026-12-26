use frost_shared::{
    panels_active_mask, to_wide_null, Appearance, FlyoutPanelSpec, FlyoutStateSnapshot,
    SharedStateChannel, TaskbarStyle, FLYOUT_COUNT, FLYOUT_STATE_FILENAME, SHM_MAGIC, SHM_VERSION,
    TAP_CLSID,
};
use std::collections::HashSet;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowRect, GetWindowThreadProcessId,
};

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;

const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_GRADIENT: u32 = 1;
const ACCENT_ENABLE_TRANSPARENTGRADIENT: u32 = 2;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

#[link(name = "user32")]
extern "system" {
    fn SetWindowCompositionAttribute(hwnd: *mut c_void, data: *mut WindowCompositionAttribData) -> i32;
}

type InitializeXamlDiagnosticsExFn = unsafe extern "system" fn(
    end_point_name: PCWSTR,
    pid: u32,
    wsz_dll_xaml_diagnostics: PCWSTR,
    wsz_tap_dll_name: PCWSTR,
    tap_clsid: GUID,
    wsz_initialization_data: PCWSTR,
) -> HRESULT;

#[derive(Debug, Clone, Copy)]
pub struct TaskbarWindow {
    pub hwnd: HWND,
    pub monitor: HMONITOR,
    pub is_primary: bool,
    pub _rect: RECT,
}

pub fn get_windows_build() -> u32 {
    let subkey = to_wide_null("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let val_name = to_wide_null("CurrentBuildNumber");
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return 0;
        }
        let mut buf = [0u16; 64];
        let mut size = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && size >= 2 {
            let len = (size as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..len]);
            s.trim().parse::<u32>().unwrap_or(0)
        } else {
            0
        }
    }
}

pub fn is_windows_11() -> bool {
    get_windows_build() >= 22000
}

/// 使用 FindWindowW / FindWindowExW 查找所有主副屏任务栏。
/// 相比 EnumWindows，此方式在 Win11 开始菜单/搜索面板激活（Shell Z-Order Band 切换）时依然 100% 可找到 Shell_TrayWnd。
pub fn enumerate_taskbars() -> Vec<TaskbarWindow> {
    let mut list = Vec::new();
    let primary_cls = to_wide_null("Shell_TrayWnd");
    let secondary_cls = to_wide_null("Shell_SecondaryTrayWnd");

    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(primary_cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                list.push(TaskbarWindow {
                    hwnd,
                    monitor,
                    is_primary: true,
                    _rect: rect,
                });
            }
        }

        let mut prev = HWND::default();
        while let Ok(hwnd) = FindWindowExW(
            HWND::default(),
            prev,
            PCWSTR(secondary_cls.as_ptr()),
            PCWSTR::null(),
        ) {
            if hwnd.0.is_null() {
                break;
            }
            let mut rect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rect);
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            list.push(TaskbarWindow {
                hwnd,
                monitor,
                is_primary: false,
                _rect: rect,
            });
            prev = hwnd;
        }
    }

    list
}

pub fn is_system_light_theme() -> bool {
    let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let val_name = to_wide_null("SystemUsesLightTheme");
    unsafe {
        let mut hkey = HKEY::default();
        if windows::Win32::System::Registry::RegOpenKeyExW(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && val != 0
    }
}

/// 应用底层窗口合成属性。
/// - Clear / Blur / Acrylic 在 Win11 下配合 XAML_BG_HIDE 使用 WCA 渲染（失焦不降级）：
///   - Blur 与 Acrylic 必须使用 AccentFlags = 0，避免 Win11 26300 DWM 强制发黑/忽略透明度；
/// - Opaque 在 Win11 下由原生 XAML SolidColorBrush 精确渲染，底层 WCA 设为全透明。
pub fn apply_composition(hwnd: HWND, appearance: Appearance, win11_xaml_active: bool) {
    let mut policy = match appearance.style {
        TaskbarStyle::Normal => AccentPolicy {
            accent_state: ACCENT_DISABLED,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        },
        TaskbarStyle::Clear => AccentPolicy {
            accent_state: ACCENT_ENABLE_TRANSPARENTGRADIENT,
            accent_flags: 2,
            gradient_color: 0x0000_0000,
            animation_id: 0,
        },
        TaskbarStyle::Blur => {
            if win11_xaml_active {
                // Win11 24H2/26H2 下旧版 ACCENT_ENABLE_BLURBEHIND (3) 在点击开始菜单时容易被 DWM 丢弃变成全透明；
                // 使用现代 ACCENT_ENABLE_ACRYLICBLURBEHIND (4, flags=0) + 极低着色实现稳定不掉帧的毛玻璃模糊。
                let tint = if is_system_light_theme() {
                    0x01_F3_F3_F3
                } else {
                    0x01_18_14_14
                };
                AccentPolicy {
                    accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
                    accent_flags: 0,
                    gradient_color: tint,
                    animation_id: 0,
                }
            } else {
                AccentPolicy {
                    accent_state: ACCENT_ENABLE_BLURBEHIND,
                    accent_flags: 0,
                    gradient_color: 0,
                    animation_id: 0,
                }
            }
        }
        TaskbarStyle::Acrylic => {
            // WCA Acrylic 在 alpha == 0 时会被 DWM 关闭，保底为 1；
            // AccentFlags 必须为 0，确保 Win11 24H2/26H2 正确平滑混合颜色与不透明度且失焦不降级。
            let mut color = appearance.to_abgr();
            if (color >> 24) == 0 {
                color |= 0x0100_0000;
            }
            AccentPolicy {
                accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
                accent_flags: 0,
                gradient_color: color,
                animation_id: 0,
            }
        }
        TaskbarStyle::LiquidGlass => {
            if win11_xaml_active {
                // Win11 下关闭发雾的 WCA 旧亚克力，交由 XAML HostBackdropBrush 直接渲染晶透液态玻璃折射管线！
                AccentPolicy {
                    accent_state: ACCENT_ENABLE_TRANSPARENTGRADIENT,
                    accent_flags: 2,
                    gradient_color: 0x0000_0000,
                    animation_id: 0,
                }
            } else {
                let mut color = appearance.to_abgr();
                if (color >> 24) == 0 {
                    color |= 0x1800_0000;
                }
                AccentPolicy {
                    accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
                    accent_flags: 0,
                    gradient_color: color,
                    animation_id: 0,
                }
            }
        }
        TaskbarStyle::Opaque => {
            if win11_xaml_active {
                AccentPolicy {
                    accent_state: ACCENT_ENABLE_TRANSPARENTGRADIENT,
                    accent_flags: 2,
                    gradient_color: 0x0000_0000,
                    animation_id: 0,
                }
            } else {
                let mut color = appearance.to_abgr();
                if (color >> 24) == 0 {
                    color |= 0xFF00_0000;
                }
                AccentPolicy {
                    accent_state: ACCENT_ENABLE_GRADIENT,
                    accent_flags: 2,
                    gradient_color: color,
                    animation_id: 0,
                }
            }
        }
    };

    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };

    unsafe {
        let _ = SetWindowCompositionAttribute(hwnd.0, &mut data);
    }
}

static WCA_NONCE: AtomicU32 = AtomicU32::new(0);

/// 强制绕过 Win11 DWM 同值缓存短路（通过最低位 1/255 肉眼不可见颜色微扰触发重绘，零闪烁；同时覆盖 Clear / Blur / Acrylic）
pub fn force_reapply_composition(hwnd: HWND, mut appearance: Appearance, win11_xaml_active: bool) {
    let bit = WCA_NONCE.fetch_add(1, Ordering::Relaxed) & 1;
    if appearance.style == TaskbarStyle::Clear
        || (appearance.style == TaskbarStyle::LiquidGlass && win11_xaml_active)
    {
        let mut policy = AccentPolicy {
            accent_state: ACCENT_ENABLE_TRANSPARENTGRADIENT,
            accent_flags: 2,
            gradient_color: bit, // alpha=0，肉眼完全透明，但绕过 DWM 同值缓存
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        unsafe {
            let _ = SetWindowCompositionAttribute(hwnd.0, &mut data);
        }
        return;
    }
    if matches!(
        appearance.style,
        TaskbarStyle::Blur | TaskbarStyle::Acrylic | TaskbarStyle::LiquidGlass
    ) {
        if appearance.style == TaskbarStyle::Blur && win11_xaml_active {
            let base = if is_system_light_theme() {
                0x01_F3_F3_F2
            } else {
                0x01_18_14_14
            };
            let mut policy = AccentPolicy {
                accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
                accent_flags: 0,
                gradient_color: base ^ bit,
                animation_id: 0,
            };
            let mut data = WindowCompositionAttribData {
                attrib: WCA_ACCENT_POLICY,
                pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
                cb_data: std::mem::size_of::<AccentPolicy>(),
            };
            unsafe {
                let _ = SetWindowCompositionAttribute(hwnd.0, &mut data);
            }
            return;
        } else {
            appearance.color ^= bit;
        }
    }
    apply_composition(hwnd, appearance, win11_xaml_active);
}

const EMBEDDED_TAP_DLL: &[u8] = include_bytes!(env!("FROSTSHELL_TAP_DLL_PATH"));

static RUNTIME_DIR_ACL_GRANTED: AtomicBool = AtomicBool::new(false);

/// 统一优先使用 C:\ProgramData\FrostShell\ 作为 TAP DLL 与跨沙箱状态文件的运行目录：
/// 该目录普通用户可写，且授予 AppContainer (*S-1-15-2-1) 与 LPAC (*S-1-15-2-2) 继承读取执行权限，
/// 彻底避免从 Downloads / 桌面 / 压缩包临时目录启动时被系统沙箱拦截！
pub fn tap_runtime_dir() -> PathBuf {
    let pd = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join("FrostShell");
    if std::fs::create_dir_all(&pd).is_ok() {
        ensure_appcontainer_acl(&pd, &RUNTIME_DIR_ACL_GRANTED, "(OI)(CI)(RX)");
        return pd;
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 确保运行目录中存在与当前版本一致的 frostshell_tap_v{N}.dll（避免旧版占用导致热升级覆写失败）
pub fn ensure_tap_dll_extracted() -> Option<PathBuf> {
    let dir = tap_runtime_dir();
    let expected_name = format!("frostshell_tap_v{SHM_VERSION}.dll");
    let dll_path = dir.join(&expected_name);

    // 尝试清理已解除占用的旧版运行时 DLL
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.starts_with("frostshell_tap") && s.ends_with(".dll") && s != expected_name {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    let needs_write = match std::fs::metadata(&dll_path) {
        Ok(meta) => meta.len() != EMBEDDED_TAP_DLL.len() as u64,
        Err(_) => true,
    };
    if needs_write {
        let _ = std::fs::write(&dll_path, EMBEDDED_TAP_DLL);
        DLL_ACL_GRANTED.store(false, Ordering::Release);
    }
    if dll_path.exists() {
        ensure_appcontainer_acl(&dll_path, &DLL_ACL_GRANTED, "(RX)");
        Some(dll_path)
    } else {
        None
    }
}

pub fn flyout_state_file_path() -> PathBuf {
    tap_runtime_dir().join(FLYOUT_STATE_FILENAME)
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
static DLL_ACL_GRANTED: AtomicBool = AtomicBool::new(false);
static STATE_ACL_GRANTED: AtomicBool = AtomicBool::new(false);

fn ensure_appcontainer_acl(path: &Path, flag: &AtomicBool, perm: &str) {
    if flag.load(Ordering::Acquire) || !path.exists() {
        return;
    }
    // 同时授予 ALL APPLICATION PACKAGES (*S-1-15-2-1) 与 ALL RESTRICTED APPLICATION PACKAGES (*S-1-15-2-2)
    let grant_ac = format!("*S-1-15-2-1:{perm}");
    let grant_lpac = format!("*S-1-15-2-2:{perm}");
    let _ = Command::new("icacls")
        .arg(path)
        .arg("/grant")
        .arg(grant_ac)
        .arg("/grant")
        .arg(grant_lpac)
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    flag.store(true, Ordering::Release);
}

/// 写入供 AppContainer 宿主（开始菜单/搜索/输入法/控制中心等）跨沙箱读取的轻量状态文件
pub fn write_flyout_state_file(panels: [FlyoutPanelSpec; FLYOUT_COUNT], shutdown: bool) {
    let path = flyout_state_file_path();
    let flyout_mask = if shutdown {
        0
    } else {
        panels_active_mask(&panels)
    };
    let snap = FlyoutStateSnapshot {
        magic: SHM_MAGIC,
        version: SHM_VERSION,
        host_pid: std::process::id(),
        shutdown: if shutdown { 1 } else { 0 },
        flyout_mask,
        _pad: 0,
        panels: if shutdown {
            [FlyoutPanelSpec::disabled(); FLYOUT_COUNT]
        } else {
            panels
        },
        heartbeat_ms: FlyoutStateSnapshot::now_ms(),
    };
    snap.write_to_file(&path);
    ensure_appcontainer_acl(&path, &STATE_ACL_GRANTED, "(R)");
}

fn enumerate_flyout_host_pids() -> Vec<u32> {
    // 注意：不包含 shellexperiencehost.exe！
    // ShellExperienceHost.exe 在闲置时会被 Windows PLM 全线程挂起，绝不可在后台向其注入，
    // 仅在其被用户点击唤醒处于前台活跃态时由 trigger_active_host_tap_injection 安全挂载。
    const TARGETS: &[&str] = &[
        "shellhost.exe",
        "startmenuexperiencehost.exe",
        "searchhost.exe",
        "textinputhost.exe",
    ];
    let mut pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                if TARGETS.contains(&exe.as_str()) {
                    pids.push(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

static TAP_INJECTING: AtomicBool = AtomicBool::new(false);
static HIGHEST_EXPLORER_EP: AtomicU32 = AtomicU32::new(16);
static INJECTED_ENDPOINTS: OnceLock<Mutex<HashSet<(u32, u32)>>> = OnceLock::new();
static ATTACHED_FLYOUT_PIDS: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();

fn injected_endpoints() -> &'static Mutex<HashSet<(u32, u32)>> {
    INJECTED_ENDPOINTS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn attached_flyout_pids() -> &'static Mutex<HashSet<u32>> {
    ATTACHED_FLYOUT_PIDS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn attached_flyout_host_count() -> usize {
    attached_flyout_pids()
        .lock()
        .map(|s| s.len())
        .unwrap_or(0)
}

const HR_ERROR_NOT_FOUND: i32 = 0x8007_0490u32 as i32;
const HR_E_FAIL: i32 = 0x8000_4005u32 as i32;

/// 扫描并挂载指定进程内的首个可用 VisualDiagConnection 端点：
/// 注意：Windows.UI.Xaml 每次成功响应后会立刻在同一线程递增创建 idx+1，因此必须在首次 hr.is_ok() 后立刻返回，
/// 绝不继续向 idx+1 链式重复注入！
fn inject_tap_first_available(
    init_fn: InitializeXamlDiagnosticsExFn,
    pid: u32,
    dll_path_w: &[u16],
    start: u32,
    end: u32,
    track_highest: bool,
) -> Option<u32> {
    let empty_w = to_wide_null("");
    for idx in start..=end {
        let already = injected_endpoints()
            .lock()
            .map(|s| s.contains(&(pid, idx)))
            .unwrap_or(false);
        if already {
            continue;
        }
        let endpoint = to_wide_null(&format!("VisualDiagConnection{idx}"));
        let hr = unsafe {
            init_fn(
                PCWSTR(endpoint.as_ptr()),
                pid,
                PCWSTR(empty_w.as_ptr()),
                PCWSTR(dll_path_w.as_ptr()),
                TAP_CLSID,
                PCWSTR(empty_w.as_ptr()),
            )
        };
        if hr.is_ok() {
            if let Ok(mut s) = injected_endpoints().lock() {
                s.insert((pid, idx));
            }
            if track_highest {
                HIGHEST_EXPLORER_EP.fetch_max(idx, Ordering::AcqRel);
            }
            return Some(idx);
        }
        // 仅当 SetSite 因为同线程 CoreDispatcher 去重主动返回 E_FAIL 时才缓存该端点；
        // 绝不把 PLM 挂起/RPC 暂不可用/权限临时错误加入黑名单，确保面板唤醒后仍可从 ep=1 正常挂载！
        if hr.0 == HR_E_FAIL {
            if let Ok(mut s) = injected_endpoints().lock() {
                s.insert((pid, idx));
            }
        }
        // 如果不是 NOT_FOUND 且不是 E_FAIL（例如宿主正处于 PLM 挂起态），直接中止本轮探测，等待其前台唤醒
        if hr.0 != HR_ERROR_NOT_FOUND && hr.0 != HR_E_FAIL {
            break;
        }
    }
    None
}

fn inject_tap_all_endpoints(
    init_fn: InitializeXamlDiagnosticsExFn,
    pid: u32,
    dll_path_w: &[u16],
    max_endpoint: u32,
    _force_all: bool,
    is_explorer: bool,
) -> bool {
    let limit = if is_explorer {
        let hi = HIGHEST_EXPLORER_EP.load(Ordering::Acquire).max(max_endpoint);
        (hi.saturating_add(120)).min(1024)
    } else {
        max_endpoint
    };
    inject_tap_first_available(init_fn, pid, dll_path_w, 1, limit, is_explorer).is_some()
}

/// 异步触发 Win11 多宿主、多 XAML 线程 Diagnostics TAP 挂载（无需管理员权限）
pub fn trigger_win11_tap_injection(channel: Arc<SharedStateChannel>, force_all: bool) {
    if !is_windows_11() {
        return;
    }
    if TAP_INJECTING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    std::thread::spawn(move || {
        let _guard = ResetFlag(&TAP_INJECTING);

        let Some(dll_path) = ensure_tap_dll_extracted() else {
            return;
        };

        if force_all {
            if let Ok(mut set) = injected_endpoints().lock() {
                set.clear();
            }
            if let Ok(mut set) = attached_flyout_pids().lock() {
                set.clear();
            }
            channel.reset_tap_status();
        }

        let xaml_dll_name = to_wide_null("Windows.UI.Xaml.dll");
        let Ok(hmod) = (unsafe { LoadLibraryW(PCWSTR(xaml_dll_name.as_ptr())) }) else {
            return;
        };
        let Some(proc) = (unsafe {
            GetProcAddress(
                hmod,
                PCSTR(b"InitializeXamlDiagnosticsEx\0".as_ptr()),
            )
        }) else {
            return;
        };
        let init_fn: InitializeXamlDiagnosticsExFn = unsafe { std::mem::transmute(proc) };

        let dll_path_str = dll_path.to_string_lossy().into_owned();
        let dll_path_w = to_wide_null(&dll_path_str);

        // 1) 仅在未连接或强制重连时挂载 Explorer 任务栏 XAML 线程（键盘布局由弹出事件触发，避免后台定时链式重注入）
        let tray_cls = to_wide_null("Shell_TrayWnd");
        if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(tray_cls.as_ptr()), PCWSTR::null()) } {
            if !hwnd.0.is_null() {
                let mut explorer_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(hwnd, Some(&mut explorer_pid));
                }
                if explorer_pid != 0 {
                    let connected = channel.state().tap_connected.load(Ordering::Acquire) != 0;
                    if force_all || !connected {
                        if inject_tap_all_endpoints(
                            init_fn,
                            explorer_pid,
                            &dll_path_w,
                            16,
                            force_all,
                            true,
                        ) {
                            channel.force_notify();
                        }
                    }
                }
            }
        }

        // 2) 挂载 Win11 系统弹出面板宿主（每个 PID 仅扫描一次，避免反复探测挂起态的 UWP 宿主进程）
        let flyout_pids = enumerate_flyout_host_pids();
        for pid in flyout_pids {
            let already_pid = attached_flyout_pids()
                .lock()
                .map(|s| s.contains(&pid))
                .unwrap_or(false);
            if already_pid && !force_all {
                continue;
            }
            if inject_tap_all_endpoints(init_fn, pid, &dll_path_w, 64, force_all, false) {
                if let Ok(mut s) = attached_flyout_pids().lock() {
                    s.insert(pid);
                }
                channel.force_notify();
            }
        }
    });
}

/// 仅当某 UWP 面板宿主（如 ShellExperienceHost.exe）处于前台活跃态时安全挂载一次，绝不触碰 PLM 挂起态进程
pub fn trigger_active_host_tap_injection(channel: Arc<SharedStateChannel>, pid: u32) {
    if !is_windows_11() || pid == 0 {
        return;
    }
    let already = attached_flyout_pids()
        .lock()
        .map(|s| s.contains(&pid))
        .unwrap_or(true);
    if already {
        return;
    }

    std::thread::spawn(move || {
        // 确认该 PID 处于前台活跃态（允许 60ms 焦点切换缓冲），确保其已脱离 PLM 挂起态
        let mut active = false;
        for attempt in 0..2 {
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            let mut fg_pid = 0u32;
            if !fg.0.is_null() {
                unsafe {
                    GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                }
            }
            if fg_pid == pid {
                active = true;
                break;
            }
            if attempt == 0 {
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
        }
        if !active {
            return;
        }

        let Some(dll_path) = ensure_tap_dll_extracted() else {
            return;
        };

        let xaml_dll_name = to_wide_null("Windows.UI.Xaml.dll");
        let Ok(hmod) = (unsafe { LoadLibraryW(PCWSTR(xaml_dll_name.as_ptr())) }) else {
            return;
        };
        let Some(proc) = (unsafe {
            GetProcAddress(
                hmod,
                PCSTR(b"InitializeXamlDiagnosticsEx\0".as_ptr()),
            )
        }) else {
            return;
        };
        let init_fn: InitializeXamlDiagnosticsExFn = unsafe { std::mem::transmute(proc) };
        let dll_path_w = to_wide_null(&dll_path.to_string_lossy());

        if inject_tap_all_endpoints(init_fn, pid, &dll_path_w, 64, false, false) {
            if let Ok(mut s) = attached_flyout_pids().lock() {
                s.insert(pid);
            }
            channel.force_notify();
        }
    });
}

static IME_SCANNING: AtomicBool = AtomicBool::new(false);
static IME_RESCAN_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_IME_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_IME_TS_MS: AtomicU64 = AtomicU64::new(0);

/// 当 Shell_InputSwitchTopLevelWindow 隐藏/销毁时重置去重闸门，避免 Windows 复用 HWND/TID 时漏扫
pub fn reset_input_switcher_gate() {
    LAST_IME_HWND.store(0, Ordering::Release);
    LAST_IME_TS_MS.store(0, Ordering::Release);
}

/// 专门针对 Shell_InputSwitchTopLevelWindow（键盘布局面板）弹出时的闭环确认挂载：
/// Win11 每次关闭并重新打开该面板都会新建一个全新 UI 线程与新 VisualDiagConnection 端点；
/// 这里通过 4 波渐进扩窗热区快扫（35/80/140/240ms，覆盖至 hi+1600），
/// 只有确认 tap_ime_count 较扫描前严格递增（真正在新弹窗里模糊了 InputSwitcher 主背景）才结束！
pub fn trigger_input_switcher_fast_scan(channel: Arc<SharedStateChannel>, ime_hwnd_raw: isize) {
    if !is_windows_11() {
        return;
    }
    let now_ms = FlyoutStateSnapshot::now_ms();
    if ime_hwnd_raw != 0 {
        let prev_hwnd = LAST_IME_HWND.load(Ordering::Acquire);
        let prev_ts = LAST_IME_TS_MS.load(Ordering::Acquire);
        // 仅对同一弹窗 400ms 内的重复 CREATE/SHOW/FOREGROUND 事件去重
        if prev_hwnd == ime_hwnd_raw && now_ms.saturating_sub(prev_ts) < 400 {
            return;
        }
        LAST_IME_HWND.store(ime_hwnd_raw, Ordering::Release);
        LAST_IME_TS_MS.store(now_ms, Ordering::Release);
    }

    if IME_SCANNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        // 若上一轮扫描尚未结束就又秒开了新弹窗，记录待重扫标记，绝不丢事件
        IME_RESCAN_PENDING.store(true, Ordering::Release);
        return;
    }

    std::thread::spawn(move || {
        let _guard = ResetFlag(&IME_SCANNING);
        let Some(dll_path) = ensure_tap_dll_extracted() else {
            return;
        };
        let tray_cls = to_wide_null("Shell_TrayWnd");
        let Ok(hwnd) = (unsafe { FindWindowW(PCWSTR(tray_cls.as_ptr()), PCWSTR::null()) }) else {
            return;
        };
        if hwnd.0.is_null() {
            return;
        }
        let mut explorer_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut explorer_pid));
        }
        if explorer_pid == 0 {
            return;
        }

        let xaml_dll_name = to_wide_null("Windows.UI.Xaml.dll");
        let Ok(hmod) = (unsafe { LoadLibraryW(PCWSTR(xaml_dll_name.as_ptr())) }) else {
            return;
        };
        let Some(proc) = (unsafe {
            GetProcAddress(
                hmod,
                PCSTR(b"InitializeXamlDiagnosticsEx\0".as_ptr()),
            )
        }) else {
            return;
        };
        let init_fn: InitializeXamlDiagnosticsExFn = unsafe { std::mem::transmute(proc) };
        let dll_path_w = to_wide_null(&dll_path.to_string_lossy());
        let empty_w = to_wide_null("");

        loop {
            IME_RESCAN_PENDING.store(false, Ordering::Release);
            let before_seq = channel.state().tap_ime_count.load(Ordering::Acquire);

            'waves: for (delay_ms, span) in [(35u64, 200u32), (80, 400), (140, 800), (240, 1600)] {
                if channel.state().tap_ime_count.load(Ordering::Acquire) > before_seq {
                    break 'waves;
                }
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                if channel.state().tap_ime_count.load(Ordering::Acquire) > before_seq {
                    break 'waves;
                }

                let hi = HIGHEST_EXPLORER_EP.load(Ordering::Acquire).max(16);
                let limit = (hi.saturating_add(span)).min(4096);
                let hot_start = hi.saturating_sub(24).max(2);

                let mut last_hit: u32 = 0;
                let mut hits: u32 = 0;

                // 先扫最近热点区间，再回扫低位区，热态命中耗时 < 2ms
                for idx in (hot_start..=limit).chain(2..hot_start) {
                    if channel.state().tap_ime_count.load(Ordering::Acquire) > before_seq {
                        break 'waves;
                    }
                    if last_hit != 0 && idx == last_hit + 1 {
                        continue;
                    }
                    let already = injected_endpoints()
                        .lock()
                        .map(|s| s.contains(&(explorer_pid, idx)))
                        .unwrap_or(false);
                    if already {
                        continue;
                    }
                    let endpoint = to_wide_null(&format!("VisualDiagConnection{idx}"));
                    let hr = unsafe {
                        init_fn(
                            PCWSTR(endpoint.as_ptr()),
                            explorer_pid,
                            PCWSTR(empty_w.as_ptr()),
                            PCWSTR(dll_path_w.as_ptr()),
                            TAP_CLSID,
                            PCWSTR(empty_w.as_ptr()),
                        )
                    };
                    if hr.is_ok() {
                        if let Ok(mut s) = injected_endpoints().lock() {
                            s.insert((explorer_pid, idx));
                        }
                        HIGHEST_EXPLORER_EP.fetch_max(idx, Ordering::AcqRel);
                        last_hit = idx;
                        hits += 1;
                        channel.force_notify();
                        // 给异步 SetSite + OnVisualTreeChange 25ms 完成 InputSwitcher 模糊并递增序号
                        std::thread::sleep(std::time::Duration::from_millis(25));
                        if channel.state().tap_ime_count.load(Ordering::Acquire) > before_seq {
                            break 'waves;
                        }
                        if hits >= 4 {
                            break;
                        }
                    } else if hr.0 != HR_ERROR_NOT_FOUND {
                        // CoreDispatcher 去重主动拒绝的同线程影子端点：缓存避免后续波次重复探测
                        if let Ok(mut s) = injected_endpoints().lock() {
                            s.insert((explorer_pid, idx));
                        }
                    }
                }
            }

            if !IME_RESCAN_PENDING.load(Ordering::Acquire) {
                break;
            }
        }
    });
}

struct ResetFlag<'a>(&'a AtomicBool);
impl<'a> Drop for ResetFlag<'a> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// 退出前优雅还原所有任务栏样式与 Win11 系统面板原貌
pub fn restore_all_taskbars(channel: &SharedStateChannel) {
    write_flyout_state_file([FlyoutPanelSpec::disabled(); FLYOUT_COUNT], true);
    channel.request_shutdown();
    let taskbars = enumerate_taskbars();
    let normal = Appearance::normal();
    for tb in &taskbars {
        apply_composition(tb.hwnd, normal, false);
    }
    std::thread::sleep(std::time::Duration::from_millis(180));
}
