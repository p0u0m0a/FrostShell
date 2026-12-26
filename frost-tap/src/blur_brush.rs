#![allow(non_snake_case)]

use crate::xaml_om::{get_element_visual, IBrush, IUIElement, WinRtColor};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use windows::core::{
    implement, interface, HRESULT, HSTRING, IInspectable, IUnknown, IUnknown_Vtbl, Interface,
    PCWSTR, GUID,
};
use windows::Foundation::Numerics::Vector2;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
};
use windows::UI::Color as UiColor;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectSourceParameter, CompositionMappingMode, Compositor,
};
use windows::Win32::Foundation::{E_BOUNDS, E_INVALIDARG, E_NOINTERFACE, E_POINTER, S_OK};
use windows::Win32::System::WinRT::RoGetActivationFactory;

const GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT: u32 = 1;

const CLSID_D2D1_GAUSSIAN_BLUR: GUID = GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5);
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5cb2d9cf_327d_459f_a0ce_40c0b2086bf7);
const CLSID_D2D1_FLOOD: GUID = GUID::from_u128(0x61c23c20_ae69_4d8e_94cf_50078df638f2);
const CLSID_D2D1_COMPOSITE: GUID = GUID::from_u128(0x48fc9f51_f6ac_48f1_8b58_3b28ac46f76d);

#[derive(Clone, Copy, PartialEq)]
pub enum BlurBrushMode {
    /// 经典磨砂/亚克力：Backdrop → GaussianBlur → Tint Flood
    Frosted { blur_amount: f32, tint: WinRtColor },
    /// 液态玻璃（Liquid Glass）：Backdrop → 通透高斯折射模糊 → 高饱和度色彩折射 (1.55x) → 晶透底色
    LiquidGlass { blur_amount: f32, tint: WinRtColor },
    /// 任务栏液态玻璃表面镜面高光反射层（顶部晶透反光 → 中部清澈 → 底部柔和折射）
    GlassSheen { tint: WinRtColor },
}

/// Windows.Graphics.Effects.Interop.IGraphicsEffectD2D1Interop
#[interface("2FC57384-A068-44D7-A331-30982FCF7177")]
unsafe trait IGraphicsEffectD2D1Interop: IUnknown {
    fn GetEffectId(&self, id: *mut GUID) -> HRESULT;
    fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT;
    fn GetPropertyCount(&self, count: *mut u32) -> HRESULT;
    fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT;
    fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT;
    fn GetSourceCount(&self, count: *mut u32) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IXamlCompositionBrushBaseFactory
#[interface("394F0823-2451-4ED8-BD24-488149B3428D")]
unsafe trait IXamlCompositionBrushBaseFactory: IUnknown {
    fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    fn CreateInstance(
        &self,
        base_interface: *mut c_void,
        inner_interface: *mut Option<IInspectable>,
        out: *mut Option<IInspectable>,
    ) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IXamlCompositionBrushBaseProtected
#[interface("1513F3D8-0457-4E1C-AD77-11C1D9879743")]
unsafe trait IXamlCompositionBrushBaseProtected: IUnknown {
    fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    fn get_CompositionBrush(&self, out: *mut Option<CompositionBrush>) -> HRESULT;
    fn put_CompositionBrush(&self, value: *mut c_void) -> HRESULT;
}

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IINSPECTABLE: GUID = GUID::from_u128(0xaf86e2e0_b12d_4c6a_9c5a_d7aa65101e90);
const IID_OVERRIDES: GUID = GUID::from_u128(0xd19127f1_38b4_4ea1_8f33_849629a4c9c1);

fn pv_to_raw(insp: windows::core::Result<IInspectable>, out: *mut *mut c_void) -> HRESULT {
    let Ok(obj) = insp else {
        return E_INVALIDARG;
    };
    let Ok(pv) = obj.cast::<IPropertyValue>() else {
        return E_NOINTERFACE;
    };
    unsafe {
        *out = pv.into_raw();
    }
    S_OK
}

unsafe fn pcwstr_eq(p: PCWSTR, expected: &str) -> bool {
    if p.is_null() {
        return false;
    }
    let mut len = 0usize;
    while *p.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(p.0, len);
    let mut it = expected.encode_utf16();
    for &c in slice {
        if it.next() != Some(c) {
            return false;
        }
    }
    it.next().is_none()
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: Mutex<HSTRING>,
    source: IGraphicsEffectSource,
    blur_amount: f32,
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        if id.is_null() {
            return E_INVALIDARG;
        }
        *id = CLSID_D2D1_GAUSSIAN_BLUR;
        S_OK
    }

    unsafe fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT {
        if index.is_null() || mapping.is_null() {
            return E_INVALIDARG;
        }
        *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        if pcwstr_eq(name, "BlurAmount") {
            *index = 0;
            S_OK
        } else if pcwstr_eq(name, "Optimization") {
            *index = 1;
            S_OK
        } else if pcwstr_eq(name, "BorderMode") {
            *index = 2;
            S_OK
        } else {
            E_INVALIDARG
        }
    }

    unsafe fn GetPropertyCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 3;
        S_OK
    }

    unsafe fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT {
        if value.is_null() {
            return E_INVALIDARG;
        }
        *value = std::ptr::null_mut();
        match index {
            0 => pv_to_raw(PropertyValue::CreateSingle(self.blur_amount), value),
            1 => pv_to_raw(PropertyValue::CreateUInt32(1), value), // OPTIMIZATION_BALANCED
            2 => pv_to_raw(PropertyValue::CreateUInt32(0), value), // BORDER_MODE_SOFT
            _ => E_BOUNDS,
        }
    }

    unsafe fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT {
        if source.is_null() {
            return E_INVALIDARG;
        }
        *source = std::ptr::null_mut();
        if index == 0 {
            *source = self.source.clone().into_raw();
            S_OK
        } else {
            E_BOUNDS
        }
    }

    unsafe fn GetSourceCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 1;
        S_OK
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct FloodEffect {
    name: Mutex<HSTRING>,
    color: WinRtColor,
}

impl IGraphicsEffectSource_Impl for FloodEffect_Impl {}

impl IGraphicsEffect_Impl for FloodEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for FloodEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        if id.is_null() {
            return E_INVALIDARG;
        }
        *id = CLSID_D2D1_FLOOD;
        S_OK
    }

    unsafe fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT {
        if index.is_null() || mapping.is_null() {
            return E_INVALIDARG;
        }
        if pcwstr_eq(name, "Color") {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            S_OK
        } else {
            E_INVALIDARG
        }
    }

    unsafe fn GetPropertyCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 1;
        S_OK
    }

    unsafe fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT {
        if value.is_null() {
            return E_INVALIDARG;
        }
        *value = std::ptr::null_mut();
        match index {
            0 => {
                let rgba = [
                    self.color.r as f32 / 255.0,
                    self.color.g as f32 / 255.0,
                    self.color.b as f32 / 255.0,
                    self.color.a as f32 / 255.0,
                ];
                pv_to_raw(PropertyValue::CreateSingleArray(&rgba), value)
            }
            _ => E_BOUNDS,
        }
    }

    unsafe fn GetSource(&self, _index: u32, source: *mut *mut c_void) -> HRESULT {
        if !source.is_null() {
            *source = std::ptr::null_mut();
        }
        E_BOUNDS
    }

    unsafe fn GetSourceCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 0;
        S_OK
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct CompositeEffect {
    name: Mutex<HSTRING>,
    source0: IGraphicsEffectSource,
    source1: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for CompositeEffect_Impl {}

impl IGraphicsEffect_Impl for CompositeEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for CompositeEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        if id.is_null() {
            return E_INVALIDARG;
        }
        *id = CLSID_D2D1_COMPOSITE;
        S_OK
    }

    unsafe fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT {
        if index.is_null() || mapping.is_null() {
            return E_INVALIDARG;
        }
        if pcwstr_eq(name, "Mode") {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            S_OK
        } else {
            E_INVALIDARG
        }
    }

    unsafe fn GetPropertyCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 1;
        S_OK
    }

    unsafe fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT {
        if value.is_null() {
            return E_INVALIDARG;
        }
        *value = std::ptr::null_mut();
        match index {
            0 => pv_to_raw(PropertyValue::CreateUInt32(0), value), // D2D1_COMPOSITE_MODE_SOURCE_OVER
            _ => E_BOUNDS,
        }
    }

    unsafe fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT {
        if source.is_null() {
            return E_INVALIDARG;
        }
        *source = std::ptr::null_mut();
        match index {
            0 => {
                *source = self.source0.clone().into_raw();
                S_OK
            }
            1 => {
                *source = self.source1.clone().into_raw();
                S_OK
            }
            _ => E_BOUNDS,
        }
    }

    unsafe fn GetSourceCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 2;
        S_OK
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct SaturationEffect {
    name: Mutex<HSTRING>,
    source: IGraphicsEffectSource,
    saturation: f32,
}

impl IGraphicsEffectSource_Impl for SaturationEffect_Impl {}

impl IGraphicsEffect_Impl for SaturationEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for SaturationEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        if id.is_null() {
            return E_INVALIDARG;
        }
        *id = CLSID_D2D1_SATURATION;
        S_OK
    }

    unsafe fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT {
        if index.is_null() || mapping.is_null() {
            return E_INVALIDARG;
        }
        if pcwstr_eq(name, "Saturation") {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            S_OK
        } else {
            E_INVALIDARG
        }
    }

    unsafe fn GetPropertyCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 1;
        S_OK
    }

    unsafe fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT {
        if value.is_null() {
            return E_INVALIDARG;
        }
        *value = std::ptr::null_mut();
        match index {
            0 => pv_to_raw(PropertyValue::CreateSingle(self.saturation), value),
            _ => E_BOUNDS,
        }
    }

    unsafe fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT {
        if source.is_null() {
            return E_INVALIDARG;
        }
        *source = std::ptr::null_mut();
        if index == 0 {
            *source = self.source.clone().into_raw();
            S_OK
        } else {
            E_BOUNDS
        }
    }

    unsafe fn GetSourceCount(&self, count: *mut u32) -> HRESULT {
        if count.is_null() {
            return E_INVALIDARG;
        }
        *count = 1;
        S_OK
    }
}

fn build_glass_sheen_brush(compositor: &Compositor, tint: WinRtColor) -> Option<CompositionBrush> {
    let grad = compositor.CreateLinearGradientBrush().ok()?;
    grad.SetMappingMode(CompositionMappingMode::Relative).ok()?;
    grad.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
    grad.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 }).ok()?;
    let stops = grad.ColorStops().ok()?;

    // 液态玻璃三段光学反射：顶部柔和镜面高光 → 中段清澈透明 → 底部微弱边缘折射
    let top_r = ((tint.r as u16 + 255) / 2) as u8;
    let top_g = ((tint.g as u16 + 255) / 2) as u8;
    let top_b = ((tint.b as u16 + 255) / 2) as u8;

    let s0 = compositor
        .CreateColorGradientStopWithOffsetAndColor(
            0.0,
            UiColor {
                A: 84,
                R: top_r,
                G: top_g,
                B: top_b,
            },
        )
        .ok()?;
    let s1 = compositor
        .CreateColorGradientStopWithOffsetAndColor(
            0.34,
            UiColor {
                A: 18,
                R: 255,
                G: 255,
                B: 255,
            },
        )
        .ok()?;
    let s2 = compositor
        .CreateColorGradientStopWithOffsetAndColor(
            0.72,
            UiColor {
                A: 6,
                R: tint.r,
                G: tint.g,
                B: tint.b,
            },
        )
        .ok()?;
    let s3 = compositor
        .CreateColorGradientStopWithOffsetAndColor(
            1.0,
            UiColor {
                A: 34,
                R: top_r,
                G: top_g,
                B: top_b,
            },
        )
        .ok()?;

    stops.Append(&s0).ok()?;
    stops.Append(&s1).ok()?;
    stops.Append(&s2).ok()?;
    stops.Append(&s3).ok()?;
    grad.cast::<CompositionBrush>().ok()
}

fn build_effect_brush(compositor: &Compositor, mode: BlurBrushMode) -> Option<CompositionBrush> {
    match mode {
        BlurBrushMode::GlassSheen { tint } => build_glass_sheen_brush(compositor, tint),
        BlurBrushMode::Frosted { blur_amount, tint } => {
            let backdrop = compositor.CreateBackdropBrush().ok()?;
            let src_param =
                CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop")).ok()?;
            let src_param_iface: IGraphicsEffectSource = src_param.cast().ok()?;

            let blur_eff: IGraphicsEffect = GaussianBlurEffect {
                name: Mutex::new(HSTRING::from("BlurEffect")),
                source: src_param_iface,
                blur_amount,
            }
            .into();
            let blur: IGraphicsEffectSource = blur_eff.cast().ok()?;

            let flood_eff: IGraphicsEffect = FloodEffect {
                name: Mutex::new(HSTRING::from("FloodEffect")),
                color: tint,
            }
            .into();
            let flood: IGraphicsEffectSource = flood_eff.cast().ok()?;

            let composite: IGraphicsEffect = CompositeEffect {
                name: Mutex::new(HSTRING::from("CompositeEffect")),
                source0: blur,
                source1: flood,
            }
            .into();

            let factory = compositor.CreateEffectFactory(&composite).ok()?;
            let effect_brush = factory.CreateBrush().ok()?;
            effect_brush
                .SetSourceParameter(&HSTRING::from("backdrop"), &backdrop)
                .ok()?;
            effect_brush.cast::<CompositionBrush>().ok()
        }
        BlurBrushMode::LiquidGlass { blur_amount, tint } => {
            let backdrop = compositor.CreateBackdropBrush().ok()?;
            let src_param =
                CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop")).ok()?;
            let src_param_iface: IGraphicsEffectSource = src_param.cast().ok()?;

            // 液态玻璃采用更清澈的折射模糊 + 1.55x 色彩饱和度增强，呈现出饱满晶莹的光学厚玻璃观感
            let crisp_blur = (blur_amount * 0.72).clamp(3.0, 32.0);
            let blur_eff: IGraphicsEffect = GaussianBlurEffect {
                name: Mutex::new(HSTRING::from("BlurEffect")),
                source: src_param_iface,
                blur_amount: crisp_blur,
            }
            .into();
            let blur: IGraphicsEffectSource = blur_eff.cast().ok()?;

            let sat_eff: IGraphicsEffect = SaturationEffect {
                name: Mutex::new(HSTRING::from("SaturationEffect")),
                source: blur,
                saturation: 1.55,
            }
            .into();
            let sat: IGraphicsEffectSource = sat_eff.cast().ok()?;

            let flood_eff: IGraphicsEffect = FloodEffect {
                name: Mutex::new(HSTRING::from("FloodEffect")),
                color: tint,
            }
            .into();
            let flood: IGraphicsEffectSource = flood_eff.cast().ok()?;

            let composite: IGraphicsEffect = CompositeEffect {
                name: Mutex::new(HSTRING::from("CompositeEffect")),
                source0: sat,
                source1: flood,
            }
            .into();

            let factory = compositor.CreateEffectFactory(&composite).ok()?;
            let effect_brush = factory.CreateBrush().ok()?;
            effect_brush
                .SetSourceParameter(&HSTRING::from("backdrop"), &backdrop)
                .ok()?;
            effect_brush.cast::<CompositionBrush>().ok()
        }
    }
}

// =============================================================================
// COM-aggregated Windows.UI.Xaml.Media.XamlCompositionBrushBase subclass
// =============================================================================

#[repr(C)]
struct InspectableVtbl {
    qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct OverridesVtbl {
    qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    on_connected: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    on_disconnected: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

#[repr(C)]
struct BlurBrushCom {
    vtbl_insp: *const InspectableVtbl,
    vtbl_ov: *const OverridesVtbl,
    ref_count: AtomicU32,
    inner: Option<IInspectable>,
    compositor: Compositor,
    params: Mutex<BlurBrushMode>,
    connected: AtomicBool,
    applied: AtomicBool,
}

static INSPECTABLE_VTBL: InspectableVtbl = InspectableVtbl {
    qi: insp_qi,
    add_ref: insp_add_ref,
    release: insp_release,
    get_iids: insp_get_iids,
    get_runtime_class_name: insp_get_rcn,
    get_trust_level: insp_get_trust,
};

static OVERRIDES_VTBL: OverridesVtbl = OverridesVtbl {
    qi: ov_qi,
    add_ref: ov_add_ref,
    release: ov_release,
    get_iids: ov_get_iids,
    get_runtime_class_name: ov_get_rcn,
    get_trust_level: ov_get_trust,
    on_connected: ov_on_connected,
    on_disconnected: ov_on_disconnected,
};

unsafe fn from_ov_ptr(ov: *mut c_void) -> *mut BlurBrushCom {
    (ov as *mut u8).sub(std::mem::size_of::<*const InspectableVtbl>()) as *mut BlurBrushCom
}

unsafe extern "system" fn insp_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*(this as *const BlurBrushCom);
    let iid = *riid;
    if iid == IID_IUNKNOWN || iid == IID_IINSPECTABLE {
        *ppv = this;
        obj.ref_count.fetch_add(1, Ordering::Relaxed);
        return S_OK;
    }
    if iid == IID_OVERRIDES {
        *ppv = (&obj.vtbl_ov as *const *const OverridesVtbl) as *mut c_void;
        obj.ref_count.fetch_add(1, Ordering::Relaxed);
        return S_OK;
    }
    if let Some(ref inner) = obj.inner {
        return inner.query(riid, ppv);
    }
    E_NOINTERFACE
}

unsafe extern "system" fn insp_add_ref(this: *mut c_void) -> u32 {
    let obj = &*(this as *const BlurBrushCom);
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn insp_release(this: *mut c_void) -> u32 {
    let obj = &mut *(this as *mut BlurBrushCom);
    let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        // 防止 inner 析构时临时 QI/Release 外部对象导致二次释放
        obj.ref_count.store(0x4000_0000, Ordering::Relaxed);
        let _ = obj.inner.take();
        drop(Box::from_raw(this as *mut BlurBrushCom));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn insp_get_iids(
    _this: *mut c_void,
    count: *mut u32,
    iids: *mut *mut GUID,
) -> HRESULT {
    if !count.is_null() {
        *count = 0;
    }
    if !iids.is_null() {
        *iids = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn insp_get_rcn(
    this: *mut c_void,
    name: *mut *mut c_void,
) -> HRESULT {
    let obj = &*(this as *const BlurBrushCom);
    if let Some(ref inner) = obj.inner {
        let raw = inner.as_raw();
        let vtbl = *(raw as *const *const usize);
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
            std::mem::transmute(*vtbl.add(4));
        return f(raw, name);
    }
    if !name.is_null() {
        *name = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn insp_get_trust(_this: *mut c_void, level: *mut i32) -> HRESULT {
    if !level.is_null() {
        *level = 0;
    }
    S_OK
}

unsafe extern "system" fn ov_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    insp_qi(from_ov_ptr(this) as *mut c_void, riid, ppv)
}

unsafe extern "system" fn ov_add_ref(this: *mut c_void) -> u32 {
    insp_add_ref(from_ov_ptr(this) as *mut c_void)
}

unsafe extern "system" fn ov_release(this: *mut c_void) -> u32 {
    insp_release(from_ov_ptr(this) as *mut c_void)
}

unsafe extern "system" fn ov_get_iids(
    this: *mut c_void,
    count: *mut u32,
    iids: *mut *mut GUID,
) -> HRESULT {
    insp_get_iids(from_ov_ptr(this) as *mut c_void, count, iids)
}

unsafe extern "system" fn ov_get_rcn(this: *mut c_void, name: *mut *mut c_void) -> HRESULT {
    insp_get_rcn(from_ov_ptr(this) as *mut c_void, name)
}

unsafe extern "system" fn ov_get_trust(this: *mut c_void, level: *mut i32) -> HRESULT {
    insp_get_trust(from_ov_ptr(this) as *mut c_void, level)
}

unsafe fn apply_inner_composition_brush(obj: &BlurBrushCom) {
    let Some(ref inner) = obj.inner else {
        return;
    };
    let Ok(prot) = inner.cast::<IXamlCompositionBrushBaseProtected>() else {
        return;
    };
    let mode = *obj.params.lock().unwrap();
    if let Some(comp_brush) = build_effect_brush(&obj.compositor, mode) {
        if prot.put_CompositionBrush(comp_brush.as_raw()).is_ok() {
            obj.applied.store(true, Ordering::Release);
        }
    }
}

unsafe extern "system" fn ov_on_connected(this: *mut c_void) -> HRESULT {
    let obj = &*(from_ov_ptr(this) as *const BlurBrushCom);
    obj.connected.store(true, Ordering::Release);
    apply_inner_composition_brush(obj);
    S_OK
}

unsafe extern "system" fn ov_on_disconnected(this: *mut c_void) -> HRESULT {
    let obj = &*(from_ov_ptr(this) as *const BlurBrushCom);
    obj.connected.store(false, Ordering::Release);
    obj.applied.store(false, Ordering::Release);
    if let Some(ref inner) = obj.inner {
        if let Ok(prot) = inner.cast::<IXamlCompositionBrushBaseProtected>() {
            let _ = prot.put_CompositionBrush(std::ptr::null_mut());
        }
    }
    S_OK
}

/// 持有由 Rust 聚合创建的 XamlBlurBrush（可反复热更新磨砂浓度，退出时安全释放）
pub struct XamlBlurBrushHandle {
    outer_raw: *mut BlurBrushCom,
    brush: IBrush,
}

unsafe impl Send for XamlBlurBrushHandle {}
unsafe impl Sync for XamlBlurBrushHandle {}

impl XamlBlurBrushHandle {
    pub fn create(ui_elem: &IUIElement, mode: BlurBrushMode) -> Option<Self> {
        let visual = get_element_visual(ui_elem)?;
        let compositor = visual.Compositor().ok()?;

        let class_name = HSTRING::from("Windows.UI.Xaml.Media.XamlCompositionBrushBase");
        let factory: IXamlCompositionBrushBaseFactory =
            unsafe { RoGetActivationFactory(&class_name).ok()? };

        let boxed = Box::new(BlurBrushCom {
            vtbl_insp: &INSPECTABLE_VTBL,
            vtbl_ov: &OVERRIDES_VTBL,
            ref_count: AtomicU32::new(1),
            inner: None,
            compositor,
            params: Mutex::new(mode),
            connected: AtomicBool::new(false),
            applied: AtomicBool::new(false),
        });
        let raw_ptr = Box::into_raw(boxed);

        let mut inner: Option<IInspectable> = None;
        let mut base_out: Option<IInspectable> = None;
        let hr = unsafe {
            factory.CreateInstance(raw_ptr as *mut c_void, &mut inner, &mut base_out)
        };
        if hr.is_err() || inner.is_none() {
            unsafe {
                insp_release(raw_ptr as *mut c_void);
            }
            return None;
        }

        unsafe {
            (*raw_ptr).inner = inner;
            // base_out 持有对 outer 的一次引用，释放它以避免额外多余计数，仅保留我们的引用 + brush 引用
            drop(base_out);

            // 直接查询 IBrush 接口（返回经由 outer 聚合后的有效 Brush）
            let mut brush_raw: *mut c_void = std::ptr::null_mut();
            if insp_qi(raw_ptr as *mut c_void, &IBrush::IID, &mut brush_raw).is_err()
                || brush_raw.is_null()
            {
                insp_release(raw_ptr as *mut c_void);
                return None;
            }
            let brush = IBrush::from_raw(brush_raw);
            // 立即写入一次 CompositionBrush，确保即使在 OnConnected 之前也能即时生效
            apply_inner_composition_brush(&*raw_ptr);

            Some(Self {
                outer_raw: raw_ptr,
                brush,
            })
        }
    }

    pub fn brush(&self) -> &IBrush {
        &self.brush
    }

    pub fn update(&self, mode: BlurBrushMode) {
        unsafe {
            let obj = &*self.outer_raw;
            let changed = {
                let mut params = obj.params.lock().unwrap();
                if *params == mode {
                    false
                } else {
                    *params = mode;
                    true
                }
            };
            if changed || !obj.applied.load(Ordering::Acquire) {
                apply_inner_composition_brush(obj);
            }
        }
    }
}

impl Drop for XamlBlurBrushHandle {
    fn drop(&mut self) {
        unsafe {
            insp_release(self.outer_raw as *mut c_void);
        }
    }
}
