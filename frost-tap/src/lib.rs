#![allow(non_snake_case)]

mod blur_brush;
mod xaml_om;

use blur_brush::{BlurBrushMode, XamlBlurBrushHandle};

use frost_shared::{
    flyout_flag_to_index, FlyoutPanelSpec, FlyoutStateSnapshot, SharedStateChannel, FLYOUT_COUNT,
    FLYOUT_FLAG_CONTROL_CENTER, FLYOUT_FLAG_INPUT_SWITCHER, FLYOUT_FLAG_NOTIFICATIONS,
    FLYOUT_FLAG_OVERFLOW, FLYOUT_FLAG_START_MENU, FLYOUT_STATE_FILENAME, FLYOUT_STYLE_ACRYLIC,
    FLYOUT_STYLE_BLUR, FLYOUT_STYLE_CLEAR, FLYOUT_STYLE_LIQUID_GLASS, FLYOUT_STYLE_NORMAL,
    FLYOUT_STYLE_OPAQUE, SHM_VERSION, TAP_CLSID, XAML_BG_ACRYLIC, XAML_BG_HIDE,
    XAML_BG_LIQUID_GLASS, XAML_BG_RESTORE, XAML_BG_SOLID,
};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::core::{implement, HRESULT, IInspectable, IUnknown, Interface, PCWSTR, GUID};
use windows::UI::Composition::Visual;
use windows::UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler};
use windows::Win32::Foundation::{
    BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, CloseHandle, E_FAIL, E_INVALIDARG,
    E_NOINTERFACE, E_POINTER, HANDLE, HMODULE, S_FALSE, S_OK, WAIT_EVENT, WAIT_OBJECT_0,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, WaitForMultipleObjects, PROCESS_SYNCHRONIZE,
};
use xaml_om::{
    create_acrylic_brush, create_solid_color_brush, extract_acrylic_brush, get_element_visual,
    get_runtime_class_name, set_is_translation_enabled, start_icon_hover_animation,
    stop_icon_animations, ui_element_add_pointer_entered, ui_element_remove_pointer_entered,
    update_acrylic_brush, vth_get_child, vth_get_children_count, vth_get_parent, AnyAcrylicBrush,
    BgTarget, IAcrylicBrush, IBorder, IBrush, IDependencyObject, IPointerEventHandler,
    IPointerEventHandler_Impl, IShape, ISolidColorBrush, IUIElement, IVisualTreeService,
    IVisualTreeServiceCallback, IVisualTreeServiceCallback2, IVisualTreeServiceCallback2_Impl,
    IVisualTreeServiceCallback_Impl, IXamlDiagnostics, ParentChildRelation, Thickness,
    VisualElement, WinRtColor, VISUAL_MUTATION_REMOVE,
};

static DLL_LOCK_COUNT: AtomicU32 = AtomicU32::new(0);
static DLL_HMODULE: AtomicIsize = AtomicIsize::new(0);
static ACTIVE_SITE_GEN: AtomicU64 = AtomicU64::new(0);
static ATTACHED_TIDS: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();
static ATTACHED_DISPATCHERS: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();

fn attached_tids() -> &'static Mutex<HashSet<u32>> {
    ATTACHED_TIDS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn attached_dispatchers() -> &'static Mutex<HashSet<usize>> {
    ATTACHED_DISPATCHERS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn release_dedup_keys_values(disp_key: usize, tid: u32) {
    if disp_key != 0 {
        if let Ok(mut set) = attached_dispatchers().lock() {
            set.remove(&disp_key);
        }
    }
    if tid != 0 {
        if let Ok(mut set) = attached_tids().lock() {
            set.remove(&tid);
        }
    }
}

fn get_dispatcher_identity(xaml_diag: &IXamlDiagnostics) -> usize {
    let mut raw: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { xaml_diag.GetDispatcher(&mut raw) };
    if hr.is_err() || raw.is_null() {
        return 0;
    }
    let holder = unsafe { IUnknown::from_raw(raw) };
    let key = holder
        .cast::<IUnknown>()
        .map(|u| u.as_raw() as usize)
        .unwrap_or(holder.as_raw() as usize);
    drop(holder);
    key
}

fn current_process_exe_lower() -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetModuleFileNameW(HMODULE::default(), &mut buf) } as usize;
    if len == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..len]);
    full.rsplit('\\')
        .next()
        .unwrap_or(&full)
        .to_ascii_lowercase()
}

fn process_default_flyout_flag() -> u32 {
    match current_process_exe_lower().as_str() {
        "startmenuexperiencehost.exe" | "searchhost.exe" | "searchapp.exe" => {
            FLYOUT_FLAG_START_MENU
        }
        "shellhost.exe" => FLYOUT_FLAG_CONTROL_CENTER,
        "shellexperiencehost.exe" => FLYOUT_FLAG_NOTIFICATIONS,
        "textinputhost.exe" => FLYOUT_FLAG_INPUT_SWITCHER,
        _ => FLYOUT_FLAG_OVERFLOW,
    }
}

fn flyout_state_file_path() -> Option<PathBuf> {
    let raw = DLL_HMODULE.load(Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    let mut buf = [0u16; 512];
    let len = unsafe { GetModuleFileNameW(HMODULE(raw as *mut c_void), &mut buf) } as usize;
    if len == 0 {
        return None;
    }
    let dll_path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    dll_path.parent().map(|d| d.join(FLYOUT_STATE_FILENAME))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DesiredVisual {
    bg_mode: u32,
    tint_argb: u32,
    hide_border: bool,
    flyout_panels: [FlyoutPanelSpec; FLYOUT_COUNT],
}

impl DesiredVisual {
    fn restore() -> Self {
        Self {
            bg_mode: XAML_BG_RESTORE,
            tint_argb: 0,
            hide_border: false,
            flyout_panels: [FlyoutPanelSpec::disabled(); FLYOUT_COUNT],
        }
    }

    fn panel_for_flag(&self, flag_bit: u32) -> FlyoutPanelSpec {
        self.flyout_panels[flyout_flag_to_index(flag_bit)]
    }
}

/// 视觉树节点元数据（用于 O(1) 判定父/祖先链，如 InputSwitcher / MenuFlyoutPresenter / L1Grid）
#[derive(Clone)]
struct NodeMeta {
    parent: u64,
    name: String,
    ty: String,
}

struct ReentryGuard<'a>(&'a AtomicBool);
impl<'a> Drop for ReentryGuard<'a> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// 任务栏背景/细线元素追踪
struct TrackedElement {
    handle: u64,
    is_border: bool,
    ui_elem: IUIElement,
    visual: Option<Visual>,
    shape: Option<IShape>,
    original_fill: Option<IBrush>,
    dispatcher: CoreDispatcher,
    brushes: Mutex<CachedBrushes>,
    applying: AtomicBool,
}

#[derive(Default)]
struct CachedBrushes {
    acrylic: Option<IAcrylicBrush>,
    solid: Option<ISolidColorBrush>,
    transparent: Option<ISolidColorBrush>,
    liquid_glass: Option<XamlBlurBrushHandle>,
    glass_rim: Option<XamlBlurBrushHandle>,
}

unsafe impl Send for TrackedElement {}
unsafe impl Sync for TrackedElement {}
unsafe impl Send for CachedBrushes {}

impl TrackedElement {
    fn set_opacity(&self, opacity: f64) {
        unsafe {
            let _ = self.ui_elem.put_Opacity(opacity);
        }
        if let Some(ref v) = self.visual {
            let _ = v.SetOpacity(opacity as f32);
        }
    }

    fn apply(&self, desired: DesiredVisual) {
        if self.applying.swap(true, Ordering::AcqRel) {
            return;
        }
        let _guard = ReentryGuard(&self.applying);

        if self.is_border {
            if desired.bg_mode == XAML_BG_LIQUID_GLASS {
                // 液态玻璃模式：为任务栏顶部边缘赋予带双高光点的晶透液态灯丝
                if let Some(ref shape) = self.shape {
                    let mode = BlurBrushMode::GlassRim {
                        light_surface: true,
                        horizontal: true,
                    };
                    let rim_opt = {
                        let mut cache = self.brushes.lock().unwrap();
                        if let Some(ref handle) = cache.glass_rim {
                            handle.update(mode);
                        } else {
                            cache.glass_rim = XamlBlurBrushHandle::create(&self.ui_elem, mode);
                        }
                        cache.glass_rim.as_ref().map(|h| h.brush().clone())
                    };
                    if let Some(brush) = rim_opt {
                        unsafe {
                            let _ = shape.put_Fill(brush.as_raw());
                        }
                    }
                }
                self.set_opacity(if desired.hide_border { 0.0 } else { 1.0 });
                return;
            }
            if let (Some(ref shape), Some(ref orig)) = (&self.shape, &self.original_fill) {
                unsafe {
                    let _ = shape.put_Fill(orig.as_raw());
                }
            }
            let opacity = if desired.hide_border { 0.0 } else { 1.0 };
            self.set_opacity(opacity);
            return;
        }

        match desired.bg_mode {
            XAML_BG_RESTORE => {
                if let (Some(ref shape), Some(ref orig)) = (&self.shape, &self.original_fill) {
                    unsafe {
                        let _ = shape.put_Fill(orig.as_raw());
                    }
                }
                self.set_opacity(1.0);
            }
            XAML_BG_HIDE => {
                // 同时把 Fill 置为全透明 + Opacity=0，即使 Win11 最大化动画试图把 Opacity 拉回 1.0 也绝不发白发灰！
                if let Some(ref shape) = self.shape {
                    let trans_opt = {
                        let mut cache = self.brushes.lock().unwrap();
                        if cache.transparent.is_none() {
                            cache.transparent = create_solid_color_brush(WinRtColor {
                                a: 0,
                                r: 0,
                                g: 0,
                                b: 0,
                            });
                        }
                        cache
                            .transparent
                            .as_ref()
                            .and_then(|s| s.cast::<IBrush>().ok())
                    };
                    if let Some(brush) = trans_opt {
                        unsafe {
                            let _ = shape.put_Fill(brush.as_raw());
                        }
                    }
                }
                self.set_opacity(0.0);
            }
            XAML_BG_ACRYLIC => {
                if let Some(ref shape) = self.shape {
                    let brush_opt = {
                        let mut cache = self.brushes.lock().unwrap();
                        if let Some(ref acrylic) = cache.acrylic {
                            update_acrylic_brush(acrylic, desired.tint_argb);
                        } else {
                            cache.acrylic = create_acrylic_brush(desired.tint_argb);
                        }
                        cache
                            .acrylic
                            .as_ref()
                            .and_then(|a| a.cast::<IBrush>().ok())
                    };
                    if let Some(brush) = brush_opt {
                        unsafe {
                            let _ = shape.put_Fill(brush.as_raw());
                        }
                        self.set_opacity(1.0);
                        return;
                    }
                }
                self.set_opacity(0.0);
            }
            XAML_BG_LIQUID_GLASS => {
                // 苹果风液态玻璃：直通 HostBackdrop 晶透折射模糊 + 1.85x 饱和度增强 + 曲面高光反射层
                if let Some(ref shape) = self.shape {
                    let mode = BlurBrushMode::LiquidGlass {
                        blur_amount: 18.0,
                        tint: WinRtColor::from_argb(desired.tint_argb),
                        use_host_backdrop: true,
                    };
                    let brush_opt = {
                        let mut cache = self.brushes.lock().unwrap();
                        if let Some(ref handle) = cache.liquid_glass {
                            handle.update(mode);
                        } else {
                            cache.liquid_glass = XamlBlurBrushHandle::create(&self.ui_elem, mode);
                        }
                        cache.liquid_glass.as_ref().map(|h| h.brush().clone())
                    };
                    if let Some(brush) = brush_opt {
                        unsafe {
                            let _ = shape.put_Fill(brush.as_raw());
                        }
                        self.set_opacity(1.0);
                        return;
                    }
                }
                self.set_opacity(0.0);
            }
            XAML_BG_SOLID => {
                if let Some(ref shape) = self.shape {
                    let color = WinRtColor::from_argb(desired.tint_argb);
                    let brush_opt = {
                        let mut cache = self.brushes.lock().unwrap();
                        if let Some(ref solid) = cache.solid {
                            unsafe {
                                let _ = solid.put_Color(color);
                            }
                        } else {
                            cache.solid = create_solid_color_brush(color);
                        }
                        cache.solid.as_ref().and_then(|s| s.cast::<IBrush>().ok())
                    };
                    if let Some(brush) = brush_opt {
                        unsafe {
                            let _ = shape.put_Fill(brush.as_raw());
                        }
                        self.set_opacity(1.0);
                        return;
                    }
                }
                self.set_opacity(0.0);
            }
            _ => {
                self.set_opacity(1.0);
            }
        }
    }
}

/// 5 大系统面板目标元素角色与所属独立开关分类
#[derive(Clone, Copy, PartialEq, Eq)]
enum FlyoutRole {
    /// 主背景容器：替换为通透的 Backdrop 高斯模糊画刷
    BlurBackground,
    /// 覆盖在主背景之上的发白遮罩层（AcrylicOverlay / LayerBorder 等）：隐藏（Opacity = 0）
    HideOverlay,
    /// 内层不透明底板（日历滚动层 / L1Grid / PageContent / InputSwitcher 内层等）：置为透明
    ClearBackground,
}

struct TrackedFlyoutTarget {
    handle: AtomicU64,
    elem_key: usize,
    flag_bit: u32,
    role: FlyoutRole,
    ui_elem: IUIElement,
    orig_opacity: f64,
    bg_target: Option<BgTarget>,
    border_iface: Option<IBorder>,
    orig_bg: Mutex<Option<IBrush>>,
    orig_border_brush: Mutex<Option<IBrush>>,
    orig_border_thickness: Option<Thickness>,
    border_modified: AtomicBool,
    dispatcher: CoreDispatcher,
    cached_blur: Mutex<Option<XamlBlurBrushHandle>>,
    cached_transparent: Mutex<Option<ISolidColorBrush>>,
    cached_solid: Mutex<Option<ISolidColorBrush>>,
    cached_rim: Mutex<Option<XamlBlurBrushHandle>>,
    applying: AtomicBool,
}

unsafe impl Send for TrackedFlyoutTarget {}
unsafe impl Sync for TrackedFlyoutTarget {}

impl TrackedFlyoutTarget {
    fn is_our_brush_raw(&self, raw: *mut c_void) -> bool {
        if let Ok(g) = self.cached_blur.lock() {
            if g.as_ref().is_some_and(|h| h.brush().as_raw() == raw) {
                return true;
            }
        }
        if let Ok(g) = self.cached_transparent.lock() {
            if g.as_ref()
                .and_then(|s| s.cast::<IBrush>().ok())
                .is_some_and(|b| b.as_raw() == raw)
            {
                return true;
            }
        }
        if let Ok(g) = self.cached_solid.lock() {
            if g.as_ref()
                .and_then(|s| s.cast::<IBrush>().ok())
                .is_some_and(|b| b.as_raw() == raw)
            {
                return true;
            }
        }
        false
    }

    fn maybe_capture_lazy_orig_bg(&self, target: &BgTarget) {
        let Ok(mut orig) = self.orig_bg.lock() else {
            return;
        };
        if orig.is_some() {
            return;
        }
        if let Some(cur) = unsafe { target.get_background() } {
            if !self.is_our_brush_raw(cur.as_raw()) {
                *orig = Some(cur);
            }
        }
    }

    fn get_or_create_transparent(&self) -> Option<IBrush> {
        let mut cache = self.cached_transparent.lock().unwrap();
        if cache.is_none() {
            *cache = create_solid_color_brush(WinRtColor {
                a: 0,
                r: 0,
                g: 0,
                b: 0,
            });
        }
        cache.as_ref().and_then(|s| s.cast::<IBrush>().ok())
    }

    fn apply_glass_rim(&self, enable: bool, tint_argb: u32) {
        let Some(ref border) = self.border_iface else {
            return;
        };
        if enable {
            // 苹果风 1.5px 斜向晶透高光玻璃包边（左上高亮白光 → 中段通透 → 右下角冰蓝折射回光）
            let r = ((tint_argb >> 16) & 0xFF) as u32;
            let g = ((tint_argb >> 8) & 0xFF) as u32;
            let b = (tint_argb & 0xFF) as u32;
            let luma = (r * 3 + g * 6 + b) / 10;
            let mode = BlurBrushMode::GlassRim {
                light_surface: luma >= 120,
                horizontal: false,
            };
            let brush_opt = {
                let mut cache = self.cached_rim.lock().unwrap();
                if let Some(ref handle) = *cache {
                    handle.update(mode);
                } else {
                    *cache = XamlBlurBrushHandle::create(&self.ui_elem, mode);
                }
                cache.as_ref().map(|h| h.brush().clone())
            };
            if let Some(b) = brush_opt {
                unsafe {
                    let _ = border.put_BorderBrush(b.as_raw());
                    let _ = border.put_BorderThickness(Thickness {
                        left: 1.5,
                        top: 1.5,
                        right: 1.5,
                        bottom: 1.5,
                    });
                }
                self.border_modified.store(true, Ordering::Release);
            }
        } else if self.border_modified.swap(false, Ordering::AcqRel) {
            let orig_b = self.orig_border_brush.lock().ok().and_then(|g| g.clone());
            unsafe {
                let raw = orig_b
                    .as_ref()
                    .map(|b| b.as_raw())
                    .unwrap_or(std::ptr::null_mut());
                let _ = border.put_BorderBrush(raw);
                if let Some(th) = self.orig_border_thickness {
                    let _ = border.put_BorderThickness(th);
                }
            }
        }
    }

    fn apply(&self, spec: FlyoutPanelSpec) {
        if self.applying.swap(true, Ordering::AcqRel) {
            return;
        }
        let _guard = ReentryGuard(&self.applying);

        let style = spec.style_code();
        let active = style != FLYOUT_STYLE_NORMAL;
        match self.role {
            FlyoutRole::HideOverlay => unsafe {
                let op = if active { 0.0 } else { self.orig_opacity };
                let _ = self.ui_elem.put_Opacity(op);
            },
            FlyoutRole::ClearBackground => {
                let Some(ref target) = self.bg_target else {
                    return;
                };
                if active {
                    self.maybe_capture_lazy_orig_bg(target);
                    if let Some(b) = self.get_or_create_transparent() {
                        unsafe {
                            target.put_background(Some(&b));
                        }
                    }
                } else {
                    let orig = self.orig_bg.lock().ok().and_then(|g| g.clone());
                    unsafe {
                        target.put_background(orig.as_ref());
                    }
                }
            }
            FlyoutRole::BlurBackground => {
                let Some(ref target) = self.bg_target else {
                    return;
                };
                match style {
                    FLYOUT_STYLE_NORMAL => {
                        self.apply_glass_rim(false, 0);
                        let orig = self.orig_bg.lock().ok().and_then(|g| g.clone());
                        unsafe {
                            target.put_background(orig.as_ref());
                        }
                    }
                    FLYOUT_STYLE_CLEAR => {
                        self.apply_glass_rim(false, 0);
                        self.maybe_capture_lazy_orig_bg(target);
                        if let Some(b) = self.get_or_create_transparent() {
                            unsafe {
                                target.put_background(Some(&b));
                            }
                        }
                    }
                    FLYOUT_STYLE_BLUR | FLYOUT_STYLE_ACRYLIC => {
                        self.apply_glass_rim(false, 0);
                        self.maybe_capture_lazy_orig_bg(target);
                        let mode = BlurBrushMode::Frosted {
                            blur_amount: spec.blur_radius(),
                            tint: WinRtColor::from_argb(spec.argb),
                        };
                        let brush_opt = {
                            let mut cache = self.cached_blur.lock().unwrap();
                            if let Some(ref blur_handle) = *cache {
                                blur_handle.update(mode);
                            } else {
                                *cache = XamlBlurBrushHandle::create(&self.ui_elem, mode);
                            }
                            cache.as_ref().map(|h| h.brush().clone())
                        };
                        if let Some(b) = brush_opt {
                            unsafe {
                                target.put_background(Some(&b));
                            }
                        }
                    }
                    FLYOUT_STYLE_LIQUID_GLASS => {
                        self.maybe_capture_lazy_orig_bg(target);
                        let mode = BlurBrushMode::LiquidGlass {
                            blur_amount: spec.blur_radius(),
                            tint: WinRtColor::from_argb(spec.argb),
                            use_host_backdrop: false,
                        };
                        let brush_opt = {
                            let mut cache = self.cached_blur.lock().unwrap();
                            if let Some(ref blur_handle) = *cache {
                                blur_handle.update(mode);
                            } else {
                                *cache = XamlBlurBrushHandle::create(&self.ui_elem, mode);
                            }
                            cache.as_ref().map(|h| h.brush().clone())
                        };
                        if let Some(b) = brush_opt {
                            unsafe {
                                target.put_background(Some(&b));
                            }
                        }
                        self.apply_glass_rim(true, spec.argb);
                    }
                    FLYOUT_STYLE_OPAQUE => {
                        self.apply_glass_rim(false, 0);
                        self.maybe_capture_lazy_orig_bg(target);
                        let color = WinRtColor::from_argb(spec.argb);
                        let brush_opt = {
                            let mut cache = self.cached_solid.lock().unwrap();
                            if let Some(ref solid) = *cache {
                                unsafe {
                                    let _ = solid.put_Color(color);
                                }
                            } else {
                                *cache = create_solid_color_brush(color);
                            }
                            cache.as_ref().and_then(|s| s.cast::<IBrush>().ok())
                        };
                        if let Some(b) = brush_opt {
                            unsafe {
                                target.put_background(Some(&b));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// 兜底：追踪未在静态清单中的其他原生 UWP / WinUI 2 AcrylicBrush，按所属面板独立样式控制
struct TrackedFlyoutBrush {
    brush_key: usize,
    flag_bit: u32,
    acrylic: AnyAcrylicBrush,
    dispatcher: CoreDispatcher,
    orig_tint_color: WinRtColor,
    orig_tint_opacity: f64,
    orig_luminosity: Option<IInspectable>,
    orig_always_fallback: bool,
}

unsafe impl Send for TrackedFlyoutBrush {}
unsafe impl Sync for TrackedFlyoutBrush {}

impl TrackedFlyoutBrush {
    fn apply(&self, spec: FlyoutPanelSpec) {
        match spec.style_code() {
            FLYOUT_STYLE_NORMAL => {
                self.acrylic.put_tint_color(self.orig_tint_color);
                self.acrylic.put_tint_opacity(self.orig_tint_opacity);
                self.acrylic.put_always_use_fallback(self.orig_always_fallback);
                self.acrylic.restore_luminosity_obj(&self.orig_luminosity);
            }
            FLYOUT_STYLE_CLEAR => {
                self.acrylic.put_always_use_fallback(false);
                self.acrylic.put_tint_opacity(0.0);
                self.acrylic.set_luminosity(Some(0.0));
            }
            FLYOUT_STYLE_BLUR => {
                let c = WinRtColor::from_argb(spec.argb | 0xFF00_0000);
                self.acrylic.put_always_use_fallback(false);
                self.acrylic.put_tint_color(c);
                self.acrylic.put_tint_opacity(0.05);
                self.acrylic.set_luminosity(Some(0.03));
            }
            FLYOUT_STYLE_ACRYLIC | FLYOUT_STYLE_LIQUID_GLASS => {
                let c = WinRtColor::from_argb(spec.argb | 0xFF00_0000);
                let op = (((spec.argb >> 24) & 0xFF) as f64 / 255.0).clamp(0.0, 1.0);
                self.acrylic.put_always_use_fallback(false);
                self.acrylic.put_tint_color(c);
                self.acrylic.put_tint_opacity(op);
                self.acrylic.set_luminosity(Some((op * 0.65).clamp(0.0, 0.90)));
            }
            FLYOUT_STYLE_OPAQUE => {
                let c = WinRtColor::from_argb(spec.argb | 0xFF00_0000);
                let op = (((spec.argb >> 24) & 0xFF) as f64 / 255.0).clamp(0.0, 1.0);
                self.acrylic.put_tint_color(c);
                self.acrylic.put_tint_opacity(op);
                self.acrylic.put_always_use_fallback(true);
            }
            _ => {}
        }
    }
}

/// 任务栏软件图标按钮追踪（鼠标悬停弹跳动画）
struct TrackedIcon {
    handle: u64,
    ui_elem: IUIElement,
    visual: Visual,
    dispatcher: CoreDispatcher,
    enter_token: i64,
}

unsafe impl Send for TrackedIcon {}
unsafe impl Sync for TrackedIcon {}

impl TrackedIcon {
    fn detach_on_ui_thread(&self) {
        unsafe {
            ui_element_remove_pointer_entered(&self.ui_elem, self.enter_token);
        }
        stop_icon_animations(&self.visual);
    }
}

#[implement(IPointerEventHandler)]
struct IconHoverHandler {
    visual: Visual,
    channel: Option<Arc<SharedStateChannel>>,
    last_trigger: Mutex<Option<Instant>>,
}

unsafe impl Send for IconHoverHandler {}
unsafe impl Sync for IconHoverHandler {}

impl IPointerEventHandler_Impl for IconHoverHandler_Impl {
    unsafe fn Invoke(&self, _sender: *mut c_void, _e: *mut c_void) -> HRESULT {
        let Some(ref ch) = self.channel else {
            return S_OK;
        };
        let s = ch.state();
        if s.shutdown.load(Ordering::Acquire) != 0 {
            return S_OK;
        }
        if s.icon_bounce_enabled.load(Ordering::Acquire) == 0 {
            return S_OK;
        }

        let now = Instant::now();
        if let Ok(mut last) = self.last_trigger.lock() {
            if let Some(prev) = *last {
                if now.duration_since(prev).as_millis() < 180 {
                    return S_OK;
                }
            }
            *last = Some(now);
        }

        let effect_code = s.icon_hover_effect.load(Ordering::Acquire);
        let height = s.icon_bounce_height.load(Ordering::Acquire).clamp(3, 16) as f32;
        start_icon_hover_animation(&self.visual, effect_code, height);
        S_OK
    }
}

struct TapInner {
    site: Option<IUnknown>,
    vts: Option<IVisualTreeService>,
    xaml_diag: Option<IXamlDiagnostics>,
    channel: Option<Arc<SharedStateChannel>>,
    state_file: Option<PathBuf>,
    attached_tid: u32,
    attached_disp_key: usize,
    nodes: HashMap<u64, NodeMeta>,
    bg_container_handles: HashSet<u64>,
    elements: Vec<Arc<TrackedElement>>,
    icons: Vec<Arc<TrackedIcon>>,
    flyout_targets: Vec<Arc<TrackedFlyoutTarget>>,
    flyout_brushes: Vec<Arc<TrackedFlyoutBrush>>,
    watcher_started: bool,
    stopped: Arc<AtomicBool>,
}

unsafe impl Send for TapInner {}
unsafe impl Sync for TapInner {}

impl TapInner {
    fn release_dedup_keys(&mut self) {
        let disp = std::mem::take(&mut self.attached_disp_key);
        let tid = std::mem::take(&mut self.attached_tid);
        release_dedup_keys_values(disp, tid);
    }
}

#[implement(IObjectWithSite, IVisualTreeServiceCallback2)]
struct TaskbarTapSite {
    inner: Arc<Mutex<TapInner>>,
}

impl TaskbarTapSite {
    fn new() -> Self {
        DLL_LOCK_COUNT.fetch_add(1, Ordering::Relaxed);
        Self {
            inner: Arc::new(Mutex::new(TapInner {
                site: None,
                vts: None,
                xaml_diag: None,
                channel: None,
                state_file: flyout_state_file_path(),
                attached_tid: 0,
                attached_disp_key: 0,
                nodes: HashMap::new(),
                bg_container_handles: HashSet::new(),
                elements: Vec::new(),
                icons: Vec::new(),
                flyout_targets: Vec::new(),
                flyout_brushes: Vec::new(),
                watcher_started: false,
                stopped: Arc::new(AtomicBool::new(false)),
            })),
        }
    }

    fn read_desired(
        channel: &Option<Arc<SharedStateChannel>>,
        state_file: &Option<PathBuf>,
    ) -> DesiredVisual {
        if let Some(ch) = channel {
            let s = ch.state();
            if s.shutdown.load(Ordering::Acquire) != 0 {
                return DesiredVisual::restore();
            }
            return DesiredVisual {
                bg_mode: s.bg_mode.load(Ordering::Acquire),
                tint_argb: s.tint_argb.load(Ordering::Acquire),
                hide_border: s.hide_border.load(Ordering::Acquire) != 0,
                flyout_panels: s.read_flyout_panels(),
            };
        }

        if let Some(ref path) = state_file {
            if let Some(snap) = FlyoutStateSnapshot::read_from_file(path) {
                let now = FlyoutStateSnapshot::now_ms();
                let stale = now > snap.heartbeat_ms && (now - snap.heartbeat_ms) > 6000;
                if snap.shutdown != 0 || stale {
                    return DesiredVisual::restore();
                }
                return DesiredVisual {
                    bg_mode: XAML_BG_RESTORE,
                    tint_argb: 0,
                    hide_border: false,
                    flyout_panels: snap.panels,
                };
            }
        }

        DesiredVisual::restore()
    }

    fn update_counts(inner: &TapInner) {
        if let Some(ref ch) = inner.channel {
            let bg_count = inner.elements.iter().filter(|e| !e.is_border).count() as u32;
            let stroke_count = inner.elements.iter().filter(|e| e.is_border).count() as u32;
            let icon_count = inner.icons.len() as u32;
            let flyout_count = (inner.flyout_targets.len() + inner.flyout_brushes.len()) as u32;
            if bg_count > 0 {
                ch.state().tap_bg_count.store(bg_count, Ordering::Release);
            }
            if stroke_count > 0 {
                ch.state()
                    .tap_stroke_count
                    .store(stroke_count, Ordering::Release);
            }
            if icon_count > 0 {
                ch.state().tap_icon_count.store(icon_count, Ordering::Release);
            }
            if flyout_count > 0 {
                ch.state()
                    .tap_flyout_count
                    .fetch_max(flyout_count, Ordering::AcqRel);
            }
        }
    }

    fn spawn_watcher(
        inner_arc: Arc<Mutex<TapInner>>,
        channel: Option<Arc<SharedStateChannel>>,
        state_file: Option<PathBuf>,
    ) {
        let stopped = {
            let guard = inner_arc.lock().unwrap();
            guard.stopped.clone()
        };

        std::thread::spawn(move || {
            if let Some(ch) = channel {
                let host_pid = ch.state().host_pid.load(Ordering::Acquire);
                let host_proc: Option<HANDLE> = if host_pid != 0 {
                    unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, host_pid).ok() }
                } else {
                    None
                };

                let mut handles = Vec::with_capacity(2);
                handles.push(ch.event_handle());
                if let Some(hp) = host_proc {
                    handles.push(hp);
                }

                let mut last_applied: Option<DesiredVisual> = None;

                loop {
                    if stopped.load(Ordering::Acquire) {
                        break;
                    }

                    let wait_res = unsafe { WaitForMultipleObjects(&handles, false, 400) };

                    let host_died =
                        host_proc.is_some() && wait_res == WAIT_EVENT(WAIT_OBJECT_0.0 + 1);
                    let shutdown_req = ch.state().shutdown.load(Ordering::Acquire) != 0;

                    if host_died || shutdown_req || stopped.load(Ordering::Acquire) {
                        // 先标记停止，杜绝重启主程序后旧 TAP 站点在 OnVisualTreeChange/OnElementStateChanged 中幽灵复活
                        stopped.store(true, Ordering::Release);
                        Self::dispatch_all(&inner_arc, DesiredVisual::restore());
                        Self::detach_all_icons(&inner_arc);
                        if let Ok(mut g) = inner_arc.lock() {
                            g.release_dedup_keys();
                            g.elements.clear();
                            g.bg_container_handles.clear();
                            g.flyout_targets.clear();
                            g.flyout_brushes.clear();
                            g.nodes.clear();
                            g.channel = None;
                        }
                        ch.state().tap_connected.store(0, Ordering::Release);
                        break;
                    }

                    let desired = DesiredVisual {
                        bg_mode: ch.state().bg_mode.load(Ordering::Acquire),
                        tint_argb: ch.state().tint_argb.load(Ordering::Acquire),
                        hide_border: ch.state().hide_border.load(Ordering::Acquire) != 0,
                        flyout_panels: ch.state().read_flyout_panels(),
                    };
                    if wait_res == WAIT_OBJECT_0 || last_applied != Some(desired) {
                        Self::dispatch_all(&inner_arc, desired);
                        last_applied = Some(desired);
                    }
                }

                if let Some(hp) = host_proc {
                    let _ = unsafe { CloseHandle(hp) };
                }
            } else {
                // AppContainer 轻量轮询线程：支持主程序退出自动还原、重启自动恢复；
                // 若检测到更高版本的主程序接管，立即彻底静默退出，绝不与新版争夺画刷控制权！
                // 同时对单次瞬态文件读取失败做 3 次连续容错，杜绝并发 I/O 导致的偶发闪回。
                let my_gen = ACTIVE_SITE_GEN.fetch_add(1, Ordering::AcqRel) + 1;
                let mut last_applied: Option<[FlyoutPanelSpec; FLYOUT_COUNT]> = None;
                let mut miss_streak: u32 = 0;
                loop {
                    if stopped.load(Ordering::Acquire)
                        || ACTIVE_SITE_GEN.load(Ordering::Acquire) != my_gen
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));

                    let snap_opt = state_file
                        .as_ref()
                        .and_then(|p| FlyoutStateSnapshot::read_raw_from_file(p));

                    let desired = match snap_opt {
                        Some(raw) => {
                            if raw.version != SHM_VERSION {
                                stopped.store(true, Ordering::Release);
                                if let Ok(mut g) = inner_arc.lock() {
                                    g.release_dedup_keys();
                                    g.flyout_targets.clear();
                                    g.flyout_brushes.clear();
                                    g.nodes.clear();
                                }
                                break;
                            }
                            let now = FlyoutStateSnapshot::now_ms();
                            let stale =
                                now > raw.heartbeat_ms && (now - raw.heartbeat_ms) > 6000;
                            if raw.shutdown != 0 {
                                miss_streak = 0;
                                DesiredVisual::restore()
                            } else if stale {
                                miss_streak += 1;
                                if miss_streak < 3 {
                                    continue;
                                }
                                DesiredVisual::restore()
                            } else {
                                miss_streak = 0;
                                DesiredVisual {
                                    bg_mode: XAML_BG_RESTORE,
                                    tint_argb: 0,
                                    hide_border: false,
                                    flyout_panels: raw.panels,
                                }
                            }
                        }
                        None => {
                            miss_streak += 1;
                            if miss_streak < 3 {
                                continue;
                            }
                            DesiredVisual::restore()
                        }
                    };

                    if last_applied != Some(desired.flyout_panels) {
                        Self::dispatch_all(&inner_arc, desired);
                        last_applied = Some(desired.flyout_panels);
                    }
                }
            }
        });
    }

    fn dispatch_all(inner_arc: &Arc<Mutex<TapInner>>, desired: DesiredVisual) {
        let (elements, targets, brushes): (
            Vec<Arc<TrackedElement>>,
            Vec<Arc<TrackedFlyoutTarget>>,
            Vec<Arc<TrackedFlyoutBrush>>,
        ) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            (
                guard.elements.clone(),
                guard.flyout_targets.clone(),
                guard.flyout_brushes.clone(),
            )
        };

        for elem in elements {
            let dispatcher = elem.dispatcher.clone();
            let elem_clone = elem.clone();
            let handler = DispatchedHandler::new(move || {
                elem_clone.apply(desired);
                Ok(())
            });
            let _ = dispatcher.RunAsync(CoreDispatcherPriority::Normal, &handler);
        }

        for tgt in targets {
            let dispatcher = tgt.dispatcher.clone();
            let tgt_clone = tgt.clone();
            let spec = desired.panel_for_flag(tgt.flag_bit);
            let handler = DispatchedHandler::new(move || {
                tgt_clone.apply(spec);
                Ok(())
            });
            let _ = dispatcher.RunAsync(CoreDispatcherPriority::Normal, &handler);
        }

        for fly in brushes {
            let dispatcher = fly.dispatcher.clone();
            let fly_clone = fly.clone();
            let spec = desired.panel_for_flag(fly.flag_bit);
            let handler = DispatchedHandler::new(move || {
                fly_clone.apply(spec);
                Ok(())
            });
            let _ = dispatcher.RunAsync(CoreDispatcherPriority::Normal, &handler);
        }
    }

    fn detach_all_icons(inner_arc: &Arc<Mutex<TapInner>>) {
        let icons: Vec<Arc<TrackedIcon>> = {
            let Ok(mut guard) = inner_arc.lock() else {
                return;
            };
            let list = guard.icons.drain(..).collect();
            Self::update_counts(&guard);
            list
        };

        for icon in icons {
            let dispatcher = icon.dispatcher.clone();
            let icon_clone = icon.clone();
            let handler = DispatchedHandler::new(move || {
                icon_clone.detach_on_ui_thread();
                Ok(())
            });
            let _ = dispatcher.RunAsync(CoreDispatcherPriority::Normal, &handler);
        }
    }
}

impl Drop for TaskbarTapSite {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.stopped.store(true, Ordering::Release);
            guard.release_dedup_keys();
        }
        DLL_LOCK_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl IObjectWithSite_Impl for TaskbarTapSite_Impl {
    fn SetSite(&self, punksite: Option<&IUnknown>) -> windows::core::Result<()> {
        let mut guard = self.inner.lock().map_err(|_| windows::core::Error::from(E_FAIL))?;

        if let Some(site) = punksite {
            let xaml_diag: IXamlDiagnostics = site.cast()?;
            let vts: IVisualTreeService = site.cast()?;

            // 优先按 XAML UI 线程的 CoreDispatcher COM 身份精确去重：
            // - 同线程链式端点（如 ShellExperienceHost 或 Explorer 任务栏的 ep2 影子端点）一律直接拦截；
            // - Explorer 内新弹出的键盘布局面板（Shell_InputSwitchTopLevelWindow）拥有独立新 UI 线程，CoreDispatcher 不同，100% 放行。
            let disp_key = get_dispatcher_identity(&xaml_diag);
            if disp_key != 0 {
                let inserted = attached_dispatchers()
                    .lock()
                    .map(|mut set| set.insert(disp_key))
                    .unwrap_or(false);
                if !inserted {
                    return Err(windows::core::Error::from(E_FAIL));
                }
                guard.attached_disp_key = disp_key;
            } else {
                let in_explorer = process_default_flyout_flag() == FLYOUT_FLAG_OVERFLOW;
                if !in_explorer {
                    let tid = unsafe { GetCurrentThreadId() };
                    let inserted = attached_tids()
                        .lock()
                        .map(|mut tids| tids.insert(tid))
                        .unwrap_or(false);
                    if !inserted {
                        return Err(windows::core::Error::from(E_FAIL));
                    }
                    guard.attached_tid = tid;
                }
            }

            let channel = SharedStateChannel::open_client().ok().map(Arc::new);
            if let Some(ref ch) = channel {
                ch.state().tap_connected.store(1, Ordering::Release);
                ch.state().tap_last_hr.store(0, Ordering::Release);
            }

            let state_file = guard.state_file.clone();
            guard.site = Some(site.clone());
            guard.xaml_diag = Some(xaml_diag);
            guard.vts = Some(vts.clone());
            guard.channel = channel.clone();

            let should_start_watcher = !guard.watcher_started;
            if should_start_watcher {
                guard.watcher_started = true;
            }
            drop(guard);

            let cb: IVisualTreeServiceCallback = unsafe { self.cast()? };
            let hr = unsafe { vts.AdviseVisualTreeChange(cb.as_raw()) };
            if hr.is_err() {
                if let Ok(mut g) = self.inner.lock() {
                    g.release_dedup_keys();
                }
                if let Some(ref ch) = channel {
                    ch.state().tap_last_hr.store(hr.0 as u32, Ordering::Release);
                }
                return Err(hr.into());
            }

            if should_start_watcher {
                TaskbarTapSite::spawn_watcher(self.inner.clone(), channel, state_file);
            }
        } else {
            guard.stopped.store(true, Ordering::Release);
            guard.release_dedup_keys();
            let vts = guard.vts.take();
            let elements: Vec<Arc<TrackedElement>> = guard.elements.drain(..).collect();
            let icons: Vec<Arc<TrackedIcon>> = guard.icons.drain(..).collect();
            let targets: Vec<Arc<TrackedFlyoutTarget>> = guard.flyout_targets.drain(..).collect();
            let brushes: Vec<Arc<TrackedFlyoutBrush>> = guard.flyout_brushes.drain(..).collect();
            guard.nodes.clear();
            guard.bg_container_handles.clear();
            if let Some(ref ch) = guard.channel {
                ch.state().tap_connected.store(0, Ordering::Release);
            }
            guard.site = None;
            guard.xaml_diag = None;
            drop(guard);

            for elem in elements {
                elem.apply(DesiredVisual::restore());
            }
            for icon in icons {
                icon.detach_on_ui_thread();
            }
            for tgt in targets {
                tgt.apply(FlyoutPanelSpec::disabled());
            }
            for fly in brushes {
                fly.apply(FlyoutPanelSpec::disabled());
            }

            if let Some(vts) = vts {
                if let Ok(cb) = unsafe { self.cast::<IVisualTreeServiceCallback>() } {
                    unsafe {
                        let _ = vts.UnadviseVisualTreeChange(cb.as_raw());
                    }
                }
            }
        }

        Ok(())
    }

    fn GetSite(&self, riid: *const GUID, ppvsite: *mut *mut c_void) -> windows::core::Result<()> {
        if ppvsite.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppvsite = std::ptr::null_mut() };

        let guard = self.inner.lock().map_err(|_| windows::core::Error::from(E_FAIL))?;
        let Some(ref site) = guard.site else {
            return Err(E_FAIL.into());
        };
        unsafe { site.query(riid, ppvsite).ok() }
    }
}

fn is_taskbar_icon_type(ty: &str) -> bool {
    matches!(
        ty,
        "Taskbar.TaskListButton"
            | "Taskbar.ExperienceToggleButton"
            | "Taskbar.OverflowToggleButton"
    )
}

fn is_tiny_leaf_type(ty: &str) -> bool {
    ty.ends_with(".TextBlock")
        || ty.ends_with(".FontIcon")
        || ty.ends_with(".SymbolIcon")
        || ty.ends_with(".PathIcon")
        || ty.ends_with(".BitmapIcon")
        || ty.ends_with(".Image")
        || ty.ends_with(".Run")
        || ty.ends_with(".Path")
        || ty.ends_with(".Ellipse")
        || ty.ends_with(".Line")
}

fn has_ancestor_type_containing(nodes: &HashMap<u64, NodeMeta>, start_parent: u64, needle: &str, max_depth: usize) -> bool {
    let mut cur = start_parent;
    for _ in 0..max_depth {
        if cur == 0 {
            break;
        }
        let Some(meta) = nodes.get(&cur) else {
            break;
        };
        if meta.ty.contains(needle) {
            return true;
        }
        cur = meta.parent;
    }
    false
}

/// 精准识别 Win11 5 大系统面板（溢出托盘 / 开始菜单 / 快捷控制中心 / 通知与日历 / 输入法切换）的背景层与遮罩层
/// 返回 (独立开关位掩码, 元素角色)
fn classify_flyout_target(
    nodes: &HashMap<u64, NodeMeta>,
    parent: u64,
    name: &str,
    ty: &str,
) -> Option<(u32, FlyoutRole)> {
    // 1) 开始菜单
    if matches!(name, "AcrylicBorder" | "AppBorder" | "AccentAppBorder") {
        return Some((FLYOUT_FLAG_START_MENU, FlyoutRole::BlurBackground));
    }
    if matches!(name, "AcrylicOverlay" | "LayerBorder" | "AccentLayerBorder") {
        return Some((FLYOUT_FLAG_START_MENU, FlyoutRole::HideOverlay));
    }

    // 2) 溢出托盘（隐藏图标弹出栏 / 右键菜单 / 跳转列表）
    if matches!(name, "OverflowFlyoutBackgroundBorder" | "JumpListRestyledAcrylic") {
        return Some((FLYOUT_FLAG_OVERFLOW, FlyoutRole::BlurBackground));
    }

    // 3) 快捷控制中心
    if matches!(name, "ControlCenterRegion" | "MediaTransportControlsRegion") {
        return Some((FLYOUT_FLAG_CONTROL_CENTER, FlyoutRole::BlurBackground));
    }
    if matches!(
        name,
        "MediaTransportControlsRoot" | "PageContent" | "FullScreenPageRoot" | "PageHeader"
    ) {
        return Some((FLYOUT_FLAG_CONTROL_CENTER, FlyoutRole::ClearBackground));
    }

    // 4) 通知中心与日历面板
    if matches!(
        name,
        "NotificationCenterGrid"
            | "CalendarCenterGrid"
            | "ToastBackgroundBorder"
            | "ToastBackgroundBorder2"
    ) {
        return Some((FLYOUT_FLAG_NOTIFICATIONS, FlyoutRole::BlurBackground));
    }
    if matches!(
        name,
        "CalendarControlScrollViewer"
            | "CalendarHeaderMinimizedOverlay"
            | "FocusGrid"
            | "ListContent"
            | "FlexibleNormalToastView"
    ) {
        return Some((FLYOUT_FLAG_NOTIFICATIONS, FlyoutRole::ClearBackground));
    }

    // 5) 键盘布局 / 输入法切换面板（OverlayPanel 在 OnVisualTreeChange 中先于父 Grid 到达，因此直接按名称+类型清空）
    if name == "ConfirmatorMainGrid" {
        return Some((FLYOUT_FLAG_INPUT_SWITCHER, FlyoutRole::BlurBackground));
    }
    if name == "OverlayPanel" && ty.ends_with(".Grid") {
        return Some((FLYOUT_FLAG_INPUT_SWITCHER, FlyoutRole::ClearBackground));
    }

    // 6) 基于父子链的精准匹配
    if let Some(p_meta) = nodes.get(&parent) {
        if ty.ends_with(".Border") {
            if p_meta.ty.ends_with(".MenuFlyoutPresenter") {
                return Some((FLYOUT_FLAG_OVERFLOW, FlyoutRole::BlurBackground));
            }
            if p_meta.name == "L1Grid" {
                return Some((FLYOUT_FLAG_CONTROL_CENTER, FlyoutRole::ClearBackground));
            }
            if let Some(gp_meta) = nodes.get(&p_meta.parent) {
                if gp_meta.name == "PageContent" {
                    return Some((FLYOUT_FLAG_CONTROL_CENTER, FlyoutRole::ClearBackground));
                }
            }
        } else if ty.ends_with(".Grid") {
            // InputSwitcher > ContentControl > ContentPresenter > Grid (主背景)
            if p_meta.ty.ends_with(".ContentPresenter")
                && has_ancestor_type_containing(nodes, p_meta.parent, "InputSwitcher", 6)
            {
                return Some((FLYOUT_FLAG_INPUT_SWITCHER, FlyoutRole::BlurBackground));
            }
            // InputSwitcher > ContentControl > ContentPresenter > Grid > Grid (内层发白底板)
            if p_meta.ty.ends_with(".Grid") {
                if let Some(gp_meta) = nodes.get(&p_meta.parent) {
                    if gp_meta.ty.ends_with(".ContentPresenter")
                        && has_ancestor_type_containing(nodes, gp_meta.parent, "InputSwitcher", 6)
                    {
                        return Some((FLYOUT_FLAG_INPUT_SWITCHER, FlyoutRole::ClearBackground));
                    }
                }
            }
        }
    }

    None
}

/// 通过实时 VisualTreeHelper::GetParent 向上判定是否位于 InputSwitcher 视觉树内
unsafe fn classify_live_input_switcher(obj: &IInspectable, ty: &str) -> Option<(u32, FlyoutRole)> {
    if !ty.ends_with(".Grid") && !ty.ends_with(".Border") {
        return None;
    }
    let p1 = vth_get_parent(obj)?;
    let p1_ty = get_runtime_class_name(&p1);

    let mut cur = p1.clone();
    let mut under_input_switcher = p1_ty.contains("InputSwitcher");
    for _ in 0..6 {
        if under_input_switcher {
            break;
        }
        let Some(next) = vth_get_parent(&cur) else {
            break;
        };
        if get_runtime_class_name(&next).contains("InputSwitcher") {
            under_input_switcher = true;
            break;
        }
        cur = next;
    }
    if !under_input_switcher {
        return None;
    }

    if ty.ends_with(".Grid") && p1_ty.ends_with(".ContentPresenter") {
        return Some((FLYOUT_FLAG_INPUT_SWITCHER, FlyoutRole::BlurBackground));
    }
    if ty.ends_with(".Grid") && p1_ty.ends_with(".Grid") {
        if let Some(p2) = vth_get_parent(&p1) {
            if get_runtime_class_name(&p2).ends_with(".ContentPresenter") {
                return Some((FLYOUT_FLAG_INPUT_SWITCHER, FlyoutRole::ClearBackground));
            }
        }
    }
    None
}

unsafe fn attach_flyout_target(
    inner_arc: &Arc<Mutex<TapInner>>,
    handle_key: u64,
    is_real_handle: bool,
    flag_bit: u32,
    role: FlyoutRole,
    inspectable: &IInspectable,
    desired: DesiredVisual,
) {
    let elem_key = inspectable
        .cast::<IUnknown>()
        .map(|u| u.as_raw() as usize)
        .unwrap_or(inspectable.as_raw() as usize);

    // 按 COM 身份去重：避免子树遍历与 OnVisualTreeChange 重复挂载同一元素而用我们的 BlurBrush 覆盖掉原始 orig_bg！
    let existing_opt = if let Ok(guard) = inner_arc.lock() {
        if guard.stopped.load(Ordering::Acquire) {
            return;
        }
        guard
            .flyout_targets
            .iter()
            .find(|t| t.elem_key == elem_key && t.role == role)
            .cloned()
    } else {
        return;
    };
    let spec = desired.panel_for_flag(flag_bit);
    if let Some(existing) = existing_opt {
        if is_real_handle && handle_key != 0 {
            existing.handle.store(handle_key, Ordering::Release);
        }
        if spec.is_active() {
            existing.apply(spec);
        }
        return;
    }

    let Ok(ui_elem) = inspectable.cast::<IUIElement>() else {
        return;
    };
    let Ok(dep_obj) = inspectable.cast::<IDependencyObject>() else {
        return;
    };
    let mut dispatcher: Option<CoreDispatcher> = None;
    if dep_obj.get_Dispatcher(&mut dispatcher).is_err() {
        return;
    }
    let Some(dispatcher) = dispatcher else {
        return;
    };

    let mut orig_opacity = 1.0f64;
    let _ = ui_elem.get_Opacity(&mut orig_opacity);
    let bg_target = if role == FlyoutRole::HideOverlay {
        None
    } else {
        BgTarget::from_inspectable(inspectable)
    };
    let orig_bg = bg_target.as_ref().and_then(|t| t.get_background());

    let border_iface = if role == FlyoutRole::BlurBackground {
        inspectable.cast::<IBorder>().ok()
    } else {
        None
    };
    let orig_border_brush = border_iface.as_ref().and_then(|b| {
        let mut out: Option<IBrush> = None;
        if b.get_BorderBrush(&mut out).is_ok() {
            out
        } else {
            None
        }
    });
    let orig_border_thickness = border_iface.as_ref().and_then(|b| {
        let mut th = Thickness {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        };
        if b.get_BorderThickness(&mut th).is_ok() {
            Some(th)
        } else {
            None
        }
    });

    let tracked = Arc::new(TrackedFlyoutTarget {
        handle: AtomicU64::new(handle_key),
        elem_key,
        flag_bit,
        role,
        ui_elem,
        orig_opacity,
        bg_target,
        border_iface,
        orig_bg: Mutex::new(orig_bg),
        orig_border_brush: Mutex::new(orig_border_brush),
        orig_border_thickness,
        border_modified: AtomicBool::new(false),
        dispatcher,
        cached_blur: Mutex::new(None),
        cached_transparent: Mutex::new(None),
        cached_solid: Mutex::new(None),
        cached_rim: Mutex::new(None),
        applying: AtomicBool::new(false),
    });

    if spec.is_active() {
        tracked.apply(spec);
    }

    let mut newly_added = false;
    if let Ok(mut guard) = inner_arc.lock() {
        if guard.stopped.load(Ordering::Acquire) {
            return;
        }
        if !guard
            .flyout_targets
            .iter()
            .any(|t| t.elem_key == elem_key && t.role == role)
        {
            guard.flyout_targets.push(tracked.clone());
            newly_added = true;
            if flag_bit == FLYOUT_FLAG_INPUT_SWITCHER && role == FlyoutRole::BlurBackground {
                if let Some(ref ch) = guard.channel {
                    // 每次真正成功挂载并模糊化一个新的 InputSwitcher 主背景 Grid，严格递增闭环确认序号
                    ch.state().tap_ime_count.fetch_add(1, Ordering::AcqRel);
                }
            }
            TaskbarTapSite::update_counts(&guard);
        }
    }

    // 新节点首次挂载后在 UI 线程低优先级再巩固应用一次，防止 Win11 各版本在模板/主题加载后覆写 Background；
    // 键盘布局面板（动态新建线程/弹窗）额外在 80ms 后巩固一次。
    if newly_added {
        let inner_low = inner_arc.clone();
        let tgt_low = tracked.clone();
        let disp_low = tracked.dispatcher.clone();
        let handler_low = DispatchedHandler::new(move || {
            let d = {
                let Ok(g) = inner_low.lock() else {
                    return Ok(());
                };
                if g.stopped.load(Ordering::Acquire) {
                    return Ok(());
                }
                TaskbarTapSite::read_desired(&g.channel, &g.state_file)
            };
            tgt_low.apply(d.panel_for_flag(tgt_low.flag_bit));
            Ok(())
        });
        let _ = disp_low.RunAsync(CoreDispatcherPriority::Low, &handler_low);

        if flag_bit == FLYOUT_FLAG_INPUT_SWITCHER {
            let inner_delay = inner_arc.clone();
            let tgt_delay = tracked.clone();
            let disp_delay = tracked.dispatcher.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(80));
                let handler = DispatchedHandler::new(move || {
                    let d = {
                        let Ok(g) = inner_delay.lock() else {
                            return Ok(());
                        };
                        if g.stopped.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        TaskbarTapSite::read_desired(&g.channel, &g.state_file)
                    };
                    tgt_delay.apply(d.panel_for_flag(tgt_delay.flag_bit));
                    Ok(())
                });
                let _ = disp_delay.RunAsync(CoreDispatcherPriority::Normal, &handler);
            });
        }
    }
}

/// 当 InputSwitcher 节点到达时，主动向下遍历其模板子树（兼容模板先建后挂的顺序）
unsafe fn walk_input_switcher_subtree(
    inner_arc: &Arc<Mutex<TapInner>>,
    root: &IInspectable,
    desired: DesiredVisual,
    depth: usize,
) {
    if depth == 0 {
        return;
    }
    let cnt = vth_get_children_count(root);
    for i in 0..cnt {
        let Some(child) = vth_get_child(root, i) else {
            continue;
        };
        let cty = get_runtime_class_name(&child);
        if let Some((flag_bit, role)) = classify_live_input_switcher(&child, &cty) {
            attach_flyout_target(inner_arc, 0, false, flag_bit, role, &child, desired);
        }
        walk_input_switcher_subtree(inner_arc, &child, desired, depth - 1);
    }
}

impl IVisualTreeServiceCallback_Impl for TaskbarTapSite_Impl {
    unsafe fn OnVisualTreeChange(
        &self,
        relation: ParentChildRelation,
        element: VisualElement,
        mutation_type: u32,
    ) -> HRESULT {
        if mutation_type == VISUAL_MUTATION_REMOVE {
            if let Ok(mut guard) = self.inner.lock() {
                if guard.stopped.load(Ordering::Acquire) {
                    return S_OK;
                }
                guard.nodes.remove(&element.handle);
                guard.bg_container_handles.remove(&element.handle);
                let before_e = guard.elements.len();
                let before_i = guard.icons.len();
                let before_t = guard.flyout_targets.len();
                guard.elements.retain(|e| e.handle != element.handle);
                guard.icons.retain(|ic| ic.handle != element.handle);
                guard
                    .flyout_targets
                    .retain(|t| t.handle.load(Ordering::Acquire) != element.handle);
                if guard.elements.len() != before_e
                    || guard.icons.len() != before_i
                    || guard.flyout_targets.len() != before_t
                {
                    TaskbarTapSite::update_counts(&guard);
                }
            }
            return S_OK;
        }

        let name = element.name.to_string_lossy();
        let ty = element.type_name.to_string_lossy();

        let (flyout_role, xaml_diag, channel, desired) = {
            let Ok(mut guard) = self.inner.lock() else {
                return S_OK;
            };
            if guard.stopped.load(Ordering::Acquire) {
                return S_OK;
            }
            let role = classify_flyout_target(&guard.nodes, relation.parent, &name, &ty);
            if ty == "Taskbar.TaskbarBackground"
                || name == "BackgroundControl"
                || name == "HoverFlyoutBackgroundControl"
            {
                guard.bg_container_handles.insert(element.handle);
            }
            guard.nodes.insert(
                element.handle,
                NodeMeta {
                    parent: relation.parent,
                    name: name.clone(),
                    ty: ty.clone(),
                },
            );
            let desired = TaskbarTapSite::read_desired(&guard.channel, &guard.state_file);
            (role, guard.xaml_diag.clone(), guard.channel.clone(), desired)
        };

        let is_bg = name == "BackgroundFill";
        let is_stroke = name == "BackgroundStroke";
        let is_icon = is_taskbar_icon_type(&ty);
        let is_input_switcher_root = ty.contains("InputSwitcher");
        let check_fallback_brush = !is_bg
            && !is_stroke
            && !is_icon
            && !is_input_switcher_root
            && flyout_role.is_none()
            && !is_tiny_leaf_type(&ty);

        if !is_bg
            && !is_stroke
            && !is_icon
            && !is_input_switcher_root
            && flyout_role.is_none()
            && !check_fallback_brush
        {
            return S_OK;
        }

        let Some(diag) = xaml_diag else {
            return S_OK;
        };

        let mut inspectable: Option<IInspectable> = None;
        if diag
            .GetIInspectableFromHandle(element.handle, &mut inspectable)
            .is_err()
        {
            return S_OK;
        }
        let Some(inspectable) = inspectable else {
            return S_OK;
        };

        // 0) InputSwitcher 根节点（仅在 explorer.exe 内执行，避免在其他宿主中无谓遍历）
        let in_explorer = process_default_flyout_flag() == FLYOUT_FLAG_OVERFLOW;
        if in_explorer && is_input_switcher_root {
            walk_input_switcher_subtree(&self.inner, &inspectable, desired, 5);
            return S_OK;
        }

        let effective_role = flyout_role.or_else(|| {
            if in_explorer {
                classify_live_input_switcher(&inspectable, &ty)
            } else {
                None
            }
        });

        // 1) 精准命中的 5 大系统面板主背景 / 遮罩层 / 内层底板
        if let Some((flag_bit, role)) = effective_role {
            attach_flyout_target(
                &self.inner,
                element.handle,
                true,
                flag_bit,
                role,
                &inspectable,
                desired,
            );
            return S_OK;
        }

        // 2) 兜底扫描其他自带 UWP / WinUI 2 AcrylicBrush 的面板元素
        if check_fallback_brush {
            let Some(acrylic) = extract_acrylic_brush(&inspectable) else {
                return S_OK;
            };
            let brush_key = acrylic.raw_key();
            let already = self
                .inner
                .lock()
                .map(|g| g.flyout_brushes.iter().any(|f| f.brush_key == brush_key))
                .unwrap_or(true);
            if already {
                return S_OK;
            }

            let Ok(dep_obj) = inspectable.cast::<IDependencyObject>() else {
                return S_OK;
            };
            let mut dispatcher: Option<CoreDispatcher> = None;
            if dep_obj.get_Dispatcher(&mut dispatcher).is_err() {
                return S_OK;
            }
            let Some(dispatcher) = dispatcher else {
                return S_OK;
            };

            let orig_tint_color = acrylic.get_tint_color();
            let orig_tint_opacity = acrylic.get_tint_opacity();
            let orig_always_fallback = acrylic.get_always_use_fallback();
            let orig_luminosity = acrylic.get_luminosity_obj();
            let flag_bit = process_default_flyout_flag();

            let tracked_fly = Arc::new(TrackedFlyoutBrush {
                brush_key,
                flag_bit,
                acrylic,
                dispatcher,
                orig_tint_color,
                orig_tint_opacity,
                orig_luminosity,
                orig_always_fallback,
            });

            let spec = desired.panel_for_flag(flag_bit);
            if spec.is_active() {
                tracked_fly.apply(spec);
            }

            if let Ok(mut guard) = self.inner.lock() {
                if !guard.flyout_brushes.iter().any(|f| f.brush_key == brush_key) {
                    guard.flyout_brushes.push(tracked_fly);
                    TaskbarTapSite::update_counts(&guard);
                }
            }
            return S_OK;
        }

        let Ok(ui_elem) = inspectable.cast::<IUIElement>() else {
            return S_OK;
        };
        let Ok(dep_obj) = inspectable.cast::<IDependencyObject>() else {
            return S_OK;
        };

        let mut dispatcher: Option<CoreDispatcher> = None;
        if dep_obj.get_Dispatcher(&mut dispatcher).is_err() {
            return S_OK;
        }
        let Some(dispatcher) = dispatcher else {
            return S_OK;
        };

        // 3) 任务栏图标悬停弹跳动画
        if is_icon {
            let _ = set_is_translation_enabled(&ui_elem, true);
            let Some(visual) = get_element_visual(&ui_elem) else {
                return S_OK;
            };

            let handler: IPointerEventHandler = IconHoverHandler {
                visual: visual.clone(),
                channel,
                last_trigger: Mutex::new(None),
            }
            .into();

            if let Some(token) = ui_element_add_pointer_entered(&ui_elem, &handler) {
                let tracked_icon = Arc::new(TrackedIcon {
                    handle: element.handle,
                    ui_elem,
                    visual,
                    dispatcher,
                    enter_token: token,
                });
                if let Ok(mut guard) = self.inner.lock() {
                    guard.icons.retain(|ic| ic.handle != element.handle);
                    guard.icons.push(tracked_icon);
                    TaskbarTapSite::update_counts(&guard);
                }
            }
            return S_OK;
        }

        // 4) 任务栏主背景 / 顶部边框线
        let visual = get_element_visual(&ui_elem);
        let shape = inspectable.cast::<IShape>().ok();
        let original_fill = shape.as_ref().and_then(|s| {
            let mut fill: Option<IBrush> = None;
            if s.get_Fill(&mut fill).is_ok() {
                fill
            } else {
                None
            }
        });

        let tracked = Arc::new(TrackedElement {
            handle: element.handle,
            is_border: is_stroke,
            ui_elem,
            visual,
            shape,
            original_fill,
            dispatcher,
            brushes: Mutex::new(CachedBrushes::default()),
            applying: AtomicBool::new(false),
        });

        tracked.apply(desired);

        if let Ok(mut guard) = self.inner.lock() {
            guard.elements.retain(|e| e.handle != element.handle);
            guard.elements.push(tracked);
            TaskbarTapSite::update_counts(&guard);
        }

        S_OK
    }
}

impl IVisualTreeServiceCallback2_Impl for TaskbarTapSite_Impl {
    unsafe fn OnElementStateChanged(
        &self,
        element: u64,
        _element_state: u32,
        _context: PCWSTR,
    ) -> HRESULT {
        let (elems_to_apply, fly_opt, desired) = {
            let Ok(guard) = self.inner.lock() else {
                return S_OK;
            };
            if guard.stopped.load(Ordering::Acquire) {
                return S_OK;
            }
            let elems = if guard.bg_container_handles.contains(&element) {
                // 当父容器 Taskbar.TaskbarBackground 发生最大化/失焦 VisualState 切换时，立即重申所有任务栏背景与细线！
                guard.elements.clone()
            } else if let Some(found_e) = guard.elements.iter().find(|e| e.handle == element) {
                vec![found_e.clone()]
            } else {
                Vec::new()
            };
            let found_f = guard
                .flyout_targets
                .iter()
                .find(|t| t.handle.load(Ordering::Acquire) == element)
                .cloned();
            (
                elems,
                found_f,
                TaskbarTapSite::read_desired(&guard.channel, &guard.state_file),
            )
        };

        for target in elems_to_apply {
            target.apply(desired);
        }
        if let Some(ft) = fly_opt {
            ft.apply(desired.panel_for_flag(ft.flag_bit));
        }
        S_OK
    }
}

#[implement(IClassFactory)]
struct TapClassFactory;

impl IClassFactory_Impl for TapClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Option<&IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if ppvobject.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppvobject = std::ptr::null_mut() };

        if punkouter.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        if riid.is_null() {
            return Err(E_INVALIDARG.into());
        }

        let site: IUnknown = TaskbarTapSite::new().into();
        let hr = unsafe { site.query(riid, ppvobject) };
        if hr.is_err() {
            return Err(E_NOINTERFACE.into());
        }
        Ok(())
    }

    fn LockServer(&self, flock: BOOL) -> windows::core::Result<()> {
        if flock.as_bool() {
            DLL_LOCK_COUNT.fetch_add(1, Ordering::Relaxed);
        } else {
            DLL_LOCK_COUNT.fetch_sub(1, Ordering::Relaxed);
        }
        Ok(())
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();

    if rclsid.is_null() || riid.is_null() {
        return E_INVALIDARG;
    }

    if *rclsid != TAP_CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }

    let factory: IUnknown = TapClassFactory.into();
    factory.query(riid, ppv)
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    if DLL_LOCK_COUNT.load(Ordering::Relaxed) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(
    hinst_dll: HMODULE,
    fdw_reason: u32,
    _lpv_reserved: *mut c_void,
) -> BOOL {
    if fdw_reason == DLL_PROCESS_ATTACH {
        DLL_HMODULE.store(hinst_dll.0 as isize, Ordering::Release);
        let _ = DisableThreadLibraryCalls(hinst_dll);
    }
    BOOL(1)
}
