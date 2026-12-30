use crate::config::TaskbarStyle;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{CreateEventW, OpenEventW, SetEvent, EVENT_ALL_ACCESS};

/// FrostShell TAP COM 类唯一标识 v15: {6939AD5C-4807-682E-3951-074E8821AD0F}
pub const TAP_CLSID: GUID = GUID::from_u128(0x6939ad5c_4807_682e_3951_074e8821ad0f);

pub const SHM_MAGIC: u32 = 0x4652_5354; // "FRST"
pub const SHM_VERSION: u32 = 15;

pub const SHM_NAME_STR: &str = "Local\\FrostShellState_v15";
pub const EVENT_NAME_STR: &str = "Local\\FrostShellEvent_v15";
pub const FLYOUT_STATE_FILENAME: &str = "frostshell_state.bin";

/// 5 大系统弹出面板数量与独立位掩码
pub const FLYOUT_COUNT: usize = 5;
pub const FLYOUT_FLAG_OVERFLOW: u32 = 1 << 0;
pub const FLYOUT_FLAG_START_MENU: u32 = 1 << 1;
pub const FLYOUT_FLAG_CONTROL_CENTER: u32 = 1 << 2;
pub const FLYOUT_FLAG_NOTIFICATIONS: u32 = 1 << 3;
pub const FLYOUT_FLAG_INPUT_SWITCHER: u32 = 1 << 4;
pub const FLYOUT_FLAG_ALL: u32 = FLYOUT_FLAG_OVERFLOW
    | FLYOUT_FLAG_START_MENU
    | FLYOUT_FLAG_CONTROL_CENTER
    | FLYOUT_FLAG_NOTIFICATIONS
    | FLYOUT_FLAG_INPUT_SWITCHER;

pub fn flyout_flag_to_index(flag_bit: u32) -> usize {
    let idx = flag_bit.trailing_zeros() as usize;
    if idx < FLYOUT_COUNT {
        idx
    } else {
        0
    }
}

/// 系统面板线协议样式码
pub const FLYOUT_STYLE_NORMAL: u32 = 0;
pub const FLYOUT_STYLE_CLEAR: u32 = 1;
pub const FLYOUT_STYLE_BLUR: u32 = 2;
pub const FLYOUT_STYLE_ACRYLIC: u32 = 3;
pub const FLYOUT_STYLE_OPAQUE: u32 = 4;
pub const FLYOUT_STYLE_LIQUID_GLASS: u32 = 5;

/// 图标悬停动效线协议码
pub const ICON_EFFECT_BOUNCE: u32 = 0;
pub const ICON_EFFECT_DOCK_ZOOM: u32 = 1;
pub const ICON_EFFECT_FLOAT_LIFT: u32 = 2;
pub const ICON_EFFECT_WIGGLE: u32 = 3;

/// 单个系统面板的跨进程紧凑视觉描述（8 字节）
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlyoutPanelSpec {
    /// 低 8 位: FLYOUT_STYLE_*，位 8..16: blur_radius (4..=40)
    pub mode_blur: u32,
    /// 0xAARRGGBB
    pub argb: u32,
}

impl FlyoutPanelSpec {
    pub const fn disabled() -> Self {
        Self {
            mode_blur: FLYOUT_STYLE_NORMAL,
            argb: 0,
        }
    }

    pub fn pack(enabled: bool, style: TaskbarStyle, argb: u32, blur_radius: u8) -> Self {
        if !enabled || style == TaskbarStyle::Normal {
            return Self::disabled();
        }
        let code = match style {
            TaskbarStyle::Normal => FLYOUT_STYLE_NORMAL,
            TaskbarStyle::Clear => FLYOUT_STYLE_CLEAR,
            TaskbarStyle::Blur => FLYOUT_STYLE_BLUR,
            TaskbarStyle::Acrylic => FLYOUT_STYLE_ACRYLIC,
            TaskbarStyle::LiquidGlass => FLYOUT_STYLE_LIQUID_GLASS,
            TaskbarStyle::Opaque => FLYOUT_STYLE_OPAQUE,
        };
        let blur = blur_radius.clamp(4, 40) as u32;
        Self {
            mode_blur: code | (blur << 8),
            argb,
        }
    }

    pub const fn style_code(self) -> u32 {
        self.mode_blur & 0xFF
    }

    pub fn blur_radius(self) -> f32 {
        (((self.mode_blur >> 8) & 0xFF) as u8).clamp(4, 40) as f32
    }

    pub const fn is_active(self) -> bool {
        self.style_code() != FLYOUT_STYLE_NORMAL
    }
}

pub fn panels_active_mask(panels: &[FlyoutPanelSpec; FLYOUT_COUNT]) -> u32 {
    let mut mask = 0u32;
    for (i, p) in panels.iter().enumerate() {
        if p.is_active() {
            mask |= 1u32 << i;
        }
    }
    mask
}

/// Win11 XAML BackgroundFill 渲染模式
pub const XAML_BG_RESTORE: u32 = 0;      // 系统原色：恢复原始 Brush 与不透明度 1.0
pub const XAML_BG_HIDE: u32 = 1;         // 隐藏 BackgroundFill（完全透明 / Blur / Acrylic 由底层 WCA 渲染）
pub const XAML_BG_ACRYLIC: u32 = 2;      // 预留：原生 XAML AcrylicBrush
pub const XAML_BG_SOLID: u32 = 3;        // 原生 Win11 XAML SolidColorBrush（精确 ARGB 纯色/半透明）
pub const XAML_BG_LIQUID_GLASS: u32 = 4; // 液态玻璃：WCA 模糊底 + XAML 顶部镜面高光反射 + 晶透高亮边线

/// 供 AppContainer 宿主（开始菜单/搜索/输入法/控制中心等）跨沙箱只读同步的轻量状态文件结构（72 字节，8 字节对齐）
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FlyoutStateSnapshot {
    pub magic: u32,
    pub version: u32,
    pub host_pid: u32,
    pub shutdown: u32,
    pub flyout_mask: u32,
    pub _pad: u32,
    pub panels: [FlyoutPanelSpec; FLYOUT_COUNT],
    pub heartbeat_ms: u64,
}

impl FlyoutStateSnapshot {
    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    pub fn write_to_file(&self, path: &Path) {
        use std::io::{Seek, SeekFrom, Write};
        let bytes = unsafe {
            std::slice::from_raw_parts(
                self as *const Self as *const u8,
                std::mem::size_of::<Self>(),
            )
        };
        // 原地覆写（不截断为 0 字节），彻底消除每 2 秒心跳刷新时 AppContainer 并发读到 0 字节闪回原版的竞态！
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .open(path)
        {
            if f.seek(SeekFrom::Start(0)).is_ok() {
                let _ = f.write_all(bytes);
                return;
            }
        }
        let _ = std::fs::write(path, bytes);
    }

    pub fn read_raw_from_file(path: &Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        if data.len() < std::mem::size_of::<Self>() {
            return None;
        }
        let snap = unsafe { std::ptr::read_unaligned(data.as_ptr() as *const Self) };
        if snap.magic == SHM_MAGIC {
            Some(snap)
        } else {
            None
        }
    }

    pub fn read_from_file(path: &Path) -> Option<Self> {
        let snap = Self::read_raw_from_file(path)?;
        if snap.magic == SHM_MAGIC && snap.version == SHM_VERSION {
            Some(snap)
        } else {
            None
        }
    }
}

/// 跨进程共享内存布局（FrostShell.exe 与 explorer.exe / ShellHost.exe 共享）
#[repr(C)]
pub struct TapSharedState {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    pub generation: AtomicU64,
    pub host_pid: AtomicU32,
    pub shutdown: AtomicU32,
    pub bg_mode: AtomicU32,
    pub hide_border: AtomicU32,
    pub tint_argb: AtomicU32,
    pub icon_bounce_enabled: AtomicU32,
    pub icon_hover_effect: AtomicU32,
    pub icon_bounce_height: AtomicU32,
    pub flyout_mask: AtomicU32,
    pub flyout_mode_blur: [AtomicU32; FLYOUT_COUNT],
    pub flyout_argb: [AtomicU32; FLYOUT_COUNT],
    pub tap_connected: AtomicU32,
    pub tap_bg_count: AtomicU32,
    pub tap_stroke_count: AtomicU32,
    pub tap_icon_count: AtomicU32,
    pub tap_flyout_count: AtomicU32,
    pub tap_ime_count: AtomicU32,
    pub tap_last_hr: AtomicU32,
}

impl TapSharedState {
    pub fn init_host(&self, host_pid: u32) {
        self.magic.store(SHM_MAGIC, Ordering::Release);
        self.version.store(SHM_VERSION, Ordering::Release);
        self.host_pid.store(host_pid, Ordering::Release);
        self.shutdown.store(0, Ordering::Release);
        self.bg_mode.store(XAML_BG_RESTORE, Ordering::Release);
        self.hide_border.store(0, Ordering::Release);
        self.tint_argb.store(0, Ordering::Release);
        self.icon_bounce_enabled.store(1, Ordering::Release);
        self.icon_hover_effect.store(ICON_EFFECT_BOUNCE, Ordering::Release);
        self.icon_bounce_height.store(8, Ordering::Release);
        self.flyout_mask.store(0, Ordering::Release);
        for i in 0..FLYOUT_COUNT {
            self.flyout_mode_blur[i].store(FLYOUT_STYLE_NORMAL, Ordering::Release);
            self.flyout_argb[i].store(0, Ordering::Release);
        }
        self.tap_connected.store(0, Ordering::Release);
        self.tap_bg_count.store(0, Ordering::Release);
        self.tap_stroke_count.store(0, Ordering::Release);
        self.tap_icon_count.store(0, Ordering::Release);
        self.tap_flyout_count.store(0, Ordering::Release);
        self.tap_ime_count.store(0, Ordering::Release);
        self.tap_last_hr.store(0, Ordering::Release);
        self.generation.store(1, Ordering::Release);
    }

    pub fn read_flyout_panels(&self) -> [FlyoutPanelSpec; FLYOUT_COUNT] {
        let mut out = [FlyoutPanelSpec::disabled(); FLYOUT_COUNT];
        for (i, slot) in out.iter_mut().enumerate() {
            slot.mode_blur = self.flyout_mode_blur[i].load(Ordering::Acquire);
            slot.argb = self.flyout_argb[i].load(Ordering::Acquire);
        }
        out
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct SharedStateChannel {
    mapping: HANDLE,
    event: HANDLE,
    view: NonNull<TapSharedState>,
}

unsafe impl Send for SharedStateChannel {}
unsafe impl Sync for SharedStateChannel {}

impl SharedStateChannel {
    pub fn create_host(host_pid: u32) -> windows::core::Result<Self> {
        let shm_name = to_wide_null(SHM_NAME_STR);
        let evt_name = to_wide_null(EVENT_NAME_STR);
        let size = std::mem::size_of::<TapSharedState>() as u32;

        unsafe {
            let mapping = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size,
                PCWSTR(shm_name.as_ptr()),
            )?;

            let view_addr = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size as usize);
            if view_addr.Value.is_null() {
                let _ = CloseHandle(mapping);
                return Err(windows::core::Error::from_win32());
            }

            let event = CreateEventW(None, false, false, PCWSTR(evt_name.as_ptr()))?;
            let view = NonNull::new_unchecked(view_addr.Value as *mut TapSharedState);
            view.as_ref().init_host(host_pid);

            Ok(Self {
                mapping,
                event,
                view,
            })
        }
    }

    pub fn open_client() -> windows::core::Result<Self> {
        let shm_name = to_wide_null(SHM_NAME_STR);
        let evt_name = to_wide_null(EVENT_NAME_STR);
        let size = std::mem::size_of::<TapSharedState>();

        unsafe {
            let mapping = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(shm_name.as_ptr()))?;
            let view_addr = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size);
            if view_addr.Value.is_null() {
                let _ = CloseHandle(mapping);
                return Err(windows::core::Error::from_win32());
            }

            let event = OpenEventW(EVENT_ALL_ACCESS, false, PCWSTR(evt_name.as_ptr()))?;
            let view = NonNull::new_unchecked(view_addr.Value as *mut TapSharedState);

            Ok(Self {
                mapping,
                event,
                view,
            })
        }
    }

    pub fn state(&self) -> &TapSharedState {
        unsafe { self.view.as_ref() }
    }

    pub fn event_handle(&self) -> HANDLE {
        self.event
    }

    pub fn notify(&self) {
        let _ = unsafe { SetEvent(self.event) };
    }

    pub fn update_xaml_appearance(
        &self,
        bg_mode: u32,
        tint_argb: u32,
        hide_border: bool,
        icon_bounce_enabled: bool,
        icon_hover_effect: u32,
        icon_bounce_height: i32,
        flyout_panels: [FlyoutPanelSpec; FLYOUT_COUNT],
    ) {
        let s = self.state();
        let hline = if hide_border { 1 } else { 0 };
        let bounce_on = if icon_bounce_enabled { 1 } else { 0 };
        let bounce_h = icon_bounce_height.clamp(3, 16) as u32;
        let fly_mask = panels_active_mask(&flyout_panels) & FLYOUT_FLAG_ALL;

        let prev_mode = s.bg_mode.swap(bg_mode, Ordering::AcqRel);
        let prev_argb = s.tint_argb.swap(tint_argb, Ordering::AcqRel);
        let prev_line = s.hide_border.swap(hline, Ordering::AcqRel);
        let prev_mask = s.flyout_mask.swap(fly_mask, Ordering::AcqRel);
        s.icon_bounce_enabled.store(bounce_on, Ordering::Release);
        s.icon_hover_effect.store(icon_hover_effect, Ordering::Release);
        s.icon_bounce_height.store(bounce_h, Ordering::Release);

        let mut any_panel_changed = false;
        for (i, spec) in flyout_panels.iter().enumerate() {
            let pm = s.flyout_mode_blur[i].swap(spec.mode_blur, Ordering::AcqRel);
            let pa = s.flyout_argb[i].swap(spec.argb, Ordering::AcqRel);
            if pm != spec.mode_blur || pa != spec.argb {
                any_panel_changed = true;
            }
        }

        if prev_mode != bg_mode
            || prev_argb != tint_argb
            || prev_line != hline
            || prev_mask != fly_mask
            || any_panel_changed
        {
            s.generation.fetch_add(1, Ordering::AcqRel);
            self.notify();
        }
    }

    pub fn force_notify(&self) {
        self.state().generation.fetch_add(1, Ordering::AcqRel);
        self.notify();
    }

    pub fn request_shutdown(&self) {
        let s = self.state();
        s.bg_mode.store(XAML_BG_RESTORE, Ordering::Release);
        s.hide_border.store(0, Ordering::Release);
        s.icon_bounce_enabled.store(0, Ordering::Release);
        s.flyout_mask.store(0, Ordering::Release);
        for i in 0..FLYOUT_COUNT {
            s.flyout_mode_blur[i].store(FLYOUT_STYLE_NORMAL, Ordering::Release);
            s.flyout_argb[i].store(0, Ordering::Release);
        }
        s.shutdown.store(1, Ordering::Release);
        s.generation.fetch_add(1, Ordering::AcqRel);
        self.notify();
    }

    pub fn reset_tap_status(&self) {
        let s = self.state();
        s.shutdown.store(0, Ordering::Release);
        s.tap_connected.store(0, Ordering::Release);
        s.tap_bg_count.store(0, Ordering::Release);
        s.tap_stroke_count.store(0, Ordering::Release);
        s.tap_icon_count.store(0, Ordering::Release);
        s.tap_flyout_count.store(0, Ordering::Release);
        s.tap_ime_count.store(0, Ordering::Release);
        s.tap_last_hr.store(0, Ordering::Release);
    }
}

impl Drop for SharedStateChannel {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.view.as_ptr() as *mut std::ffi::c_void,
            });
            let _ = CloseHandle(self.mapping);
            let _ = CloseHandle(self.event);
        }
    }
}
