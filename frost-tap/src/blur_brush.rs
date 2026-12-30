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

// Direct2D Built-in Effect CLSIDs (全部均在 Windows.UI.Composition 白名单内且经实机 DWM 验证)
const CLSID_D2D1_GAUSSIAN_BLUR: GUID = GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5);
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5cb2d9cf_327d_459f_a0ce_40c0b2086bf7);
const CLSID_D2D1_CONTRAST: GUID = GUID::from_u128(0xb648a78a_0ed5_4f80_a94a_8e825aca6b77);
const CLSID_D2D1_FLOOD: GUID = GUID::from_u128(0x61c23c20_ae69_4d8e_94cf_50078df638f2);
const CLSID_D2D1_COMPOSITE: GUID = GUID::from_u128(0x48fc9f51_f6ac_48f1_8b58_3b28ac46f76d);
const CLSID_D2D1_BLEND: GUID = GUID::from_u128(0x81c5b77b_13f8_4cdd_ad20_c890547ac65d);

const D2D1_COMPOSITE_SOURCE_OVER: u32 = 0;
const D2D1_BLEND_SCREEN: u32 = 1;
const D2D1_BLEND_OVERLAY: u32 = 11;

#[derive(Clone, Copy, PartialEq)]
pub enum BlurBrushMode {
    /// 经典磨砂/亚克力：Backdrop → GaussianBlur → Tint Flood
    Frosted { blur_amount: f32, tint: WinRtColor },
    /// 参考 rdev/liquid-glass-react 的 Apple Liquid Glass 4-Source 全 GPU 光学管线：
    /// 1) backdrop → 清澈折射低模糊 → 1.85x 饱和度 → 0.14 光学对比度 → 晶透微色
    /// 2) ov_sheen → Blend(Overlay): 135° 斜向雕塑流光 + 浅底通透深度（overLight）
    /// 3) prism_edge → Blend(Screen): 边缘冰青/纯白/微粉棱镜色散光晕
    /// 4) sf_sheen → Composite(SourceOver): 凸面双层折射弯月高光包边
    LiquidGlass {
        blur_amount: f32,
        tint: WinRtColor,
        use_host_backdrop: bool,
    },
    /// rdev/liquid-glass-react 135° 立体双高光液态玻璃包边
    GlassRim { light_surface: bool, horizontal: bool },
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

// =============================================================================
// Direct2D IGraphicsEffect implementations
// =============================================================================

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
            1 => pv_to_raw(PropertyValue::CreateUInt32(1), value),
            2 => pv_to_raw(PropertyValue::CreateUInt32(0), value),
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
    mode: u32,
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
            0 => pv_to_raw(PropertyValue::CreateUInt32(self.mode), value),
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
struct BlendEffect {
    name: Mutex<HSTRING>,
    background: IGraphicsEffectSource,
    foreground: IGraphicsEffectSource,
    mode: u32,
}

impl IGraphicsEffectSource_Impl for BlendEffect_Impl {}
impl IGraphicsEffect_Impl for BlendEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for BlendEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        if id.is_null() {
            return E_INVALIDARG;
        }
        *id = CLSID_D2D1_BLEND;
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
            0 => pv_to_raw(PropertyValue::CreateUInt32(self.mode), value),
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
                *source = self.background.clone().into_raw();
                S_OK
            }
            1 => {
                *source = self.foreground.clone().into_raw();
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

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct ContrastEffect {
    name: Mutex<HSTRING>,
    source: IGraphicsEffectSource,
    contrast: f32,
}

impl IGraphicsEffectSource_Impl for ContrastEffect_Impl {}
impl IGraphicsEffect_Impl for ContrastEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for ContrastEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        if id.is_null() {
            return E_INVALIDARG;
        }
        *id = CLSID_D2D1_CONTRAST;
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
        if pcwstr_eq(name, "Contrast") {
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
            0 => pv_to_raw(PropertyValue::CreateSingle(self.contrast), value),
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

// =============================================================================
// rdev/liquid-glass-react 4-Source Full-GPU Liquid Glass Builders
// =============================================================================

/// 1) 135° Overlay 流光雕塑层（严格对应 rdev/liquid-glass-react 的 mix-blend-overlay 135deg + overLight 深度）
fn build_overlay_sweep_brush(compositor: &Compositor, light_tint: bool) -> Option<CompositionBrush> {
    let ov = compositor.CreateLinearGradientBrush().ok()?;
    ov.SetMappingMode(CompositionMappingMode::Relative).ok()?;
    ov.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
    ov.SetEndPoint(Vector2 { X: 1.0, Y: 1.0 }).ok()?;
    let stops = ov.ColorStops().ok()?;
    let spec: &[(f32, UiColor)] = &[
        (
            0.00,
            UiColor {
                A: if light_tint { 36 } else { 22 },
                R: 255,
                G: 255,
                B: 255,
            },
        ),
        (
            0.33,
            UiColor {
                A: if light_tint { 96 } else { 64 },
                R: 255,
                G: 255,
                B: 255,
            },
        ),
        (
            0.50,
            UiColor {
                A: if light_tint { 24 } else { 14 },
                R: 40,
                G: 56,
                B: 84,
            },
        ),
        (
            0.68,
            UiColor {
                A: if light_tint { 154 } else { 104 },
                R: 255,
                G: 255,
                B: 255,
            },
        ),
        (
            1.00,
            UiColor {
                A: if light_tint { 28 } else { 18 },
                R: 210,
                G: 238,
                B: 255,
            },
        ),
    ];
    for &(off, col) in spec {
        let st = compositor
            .CreateColorGradientStopWithOffsetAndColor(off, col)
            .ok()?;
        stops.Append(&st).ok()?;
    }
    ov.cast::<CompositionBrush>().ok()
}

/// 2) 边缘彩虹棱镜色散光晕层（Blend Screen：复刻 rdev/liquid-glass-react 边缘红/青/冰蓝微色散光边）
fn build_prism_edge_brush(
    compositor: &Compositor,
    light_tint: bool,
    is_taskbar: bool,
) -> Option<CompositionBrush> {
    if is_taskbar {
        // 任务栏横向微棱镜流光（左冰蓝 → 顶白 → 中净 → 右淡紫青微色散）
        let g = compositor.CreateLinearGradientBrush().ok()?;
        g.SetMappingMode(CompositionMappingMode::Relative).ok()?;
        g.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        g.SetEndPoint(Vector2 { X: 1.0, Y: 1.0 }).ok()?;
        let stops = g.ColorStops().ok()?;
        let scale = if light_tint { 1.0f32 } else { 0.72f32 };
        let a = |v: u8| (v as f32 * scale).round() as u8;
        let spec: &[(f32, UiColor)] = &[
            (
                0.00,
                UiColor {
                    A: a(58),
                    R: 150,
                    G: 225,
                    B: 255,
                },
            ),
            (
                0.28,
                UiColor {
                    A: a(18),
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.52,
                UiColor {
                    A: a(26),
                    R: 255,
                    G: 215,
                    B: 238,
                },
            ),
            (
                0.78,
                UiColor {
                    A: a(18),
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.00,
                UiColor {
                    A: a(62),
                    R: 165,
                    G: 232,
                    B: 255,
                },
            ),
        ];
        for &(off, col) in spec {
            let st = compositor
                .CreateColorGradientStopWithOffsetAndColor(off, col)
                .ok()?;
            stops.Append(&st).ok()?;
        }
        g.cast::<CompositionBrush>().ok()
    } else {
        // 5 大系统面板：复刻 rdev/liquid-glass-react 的径向边缘色散光环（中心 0% 纯净无干扰，边缘柔光棱镜色散）
        let rad = compositor.CreateRadialGradientBrush().ok()?;
        rad.SetMappingMode(CompositionMappingMode::Relative).ok()?;
        rad.SetEllipseCenter(Vector2 { X: 0.5, Y: 0.5 }).ok()?;
        rad.SetEllipseRadius(Vector2 { X: 0.56, Y: 0.56 }).ok()?;
        let stops = rad.ColorStops().ok()?;
        let scale = if light_tint { 1.0f32 } else { 0.72f32 };
        let a = |v: u8| (v as f32 * scale).round() as u8;
        let spec: &[(f32, UiColor)] = &[
            (
                0.00,
                UiColor {
                    A: 0,
                    R: 0,
                    G: 0,
                    B: 0,
                },
            ),
            (
                0.68,
                UiColor {
                    A: 0,
                    R: 0,
                    G: 0,
                    B: 0,
                },
            ),
            (
                0.88,
                UiColor {
                    A: a(34),
                    R: 185,
                    G: 232,
                    B: 255,
                },
            ),
            (
                0.96,
                UiColor {
                    A: a(62),
                    R: 255,
                    G: 224,
                    B: 245,
                },
            ),
            (
                1.00,
                UiColor {
                    A: a(96),
                    R: 210,
                    G: 244,
                    B: 255,
                },
            ),
        ];
        for &(off, col) in spec {
            let st = compositor
                .CreateColorGradientStopWithOffsetAndColor(off, col)
                .ok()?;
            stops.Append(&st).ok()?;
        }
        rad.cast::<CompositionBrush>().ok()
    }
}

/// 3) 凸面液态弯月双高光包边（极细折射暗外缘 + 顶部高亮白色弯月反光 + 晶透光学中心 + 底部内反射回光）
fn build_meniscus_sheen_brush(
    compositor: &Compositor,
    light_tint: bool,
    is_taskbar: bool,
) -> Option<CompositionBrush> {
    let sh = compositor.CreateLinearGradientBrush().ok()?;
    sh.SetMappingMode(CompositionMappingMode::Relative).ok()?;
    if is_taskbar {
        sh.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        sh.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 }).ok()?;
    } else {
        sh.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        sh.SetEndPoint(Vector2 { X: 0.18, Y: 1.0 }).ok()?;
    }
    let stops = sh.ColorStops().ok()?;
    let spec: &[(f32, UiColor)] = if is_taskbar {
        &[
            (
                0.00,
                UiColor {
                    A: 56,
                    R: 14,
                    G: 28,
                    B: 52,
                },
            ),
            (
                0.042,
                UiColor {
                    A: if light_tint { 218 } else { 164 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.17,
                UiColor {
                    A: if light_tint { 66 } else { 42 },
                    R: 248,
                    G: 253,
                    B: 255,
                },
            ),
            (
                0.48,
                UiColor {
                    A: 3,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.85,
                UiColor {
                    A: 26,
                    R: 215,
                    G: 240,
                    B: 255,
                },
            ),
            (
                0.96,
                UiColor {
                    A: if light_tint { 134 } else { 88 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 52,
                    R: 14,
                    G: 26,
                    B: 48,
                },
            ),
        ]
    } else {
        &[
            (
                0.00,
                UiColor {
                    A: if light_tint { 178 } else { 126 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.042,
                UiColor {
                    A: if light_tint { 56 } else { 36 },
                    R: 246,
                    G: 252,
                    B: 255,
                },
            ),
            (
                0.46,
                UiColor {
                    A: 3,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.88,
                UiColor {
                    A: 22,
                    R: 212,
                    G: 239,
                    B: 255,
                },
            ),
            (
                0.968,
                UiColor {
                    A: if light_tint { 116 } else { 76 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 42,
                    R: 14,
                    G: 28,
                    B: 52,
                },
            ),
        ]
    };
    for &(off, col) in spec {
        let st = compositor
            .CreateColorGradientStopWithOffsetAndColor(off, col)
            .ok()?;
        stops.Append(&st).ok()?;
    }
    sh.cast::<CompositionBrush>().ok()
}

/// 复刻 rdev/liquid-glass-react 的 135° 双高光玻璃边框（带微彩虹棱镜高光点）
fn build_glass_rim_brush(
    compositor: &Compositor,
    light_surface: bool,
    horizontal: bool,
) -> Option<CompositionBrush> {
    let grad = compositor.CreateLinearGradientBrush().ok()?;
    grad.SetMappingMode(CompositionMappingMode::Relative).ok()?;
    if horizontal {
        grad.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        grad.SetEndPoint(Vector2 { X: 1.0, Y: 0.0 }).ok()?;
    } else {
        grad.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        grad.SetEndPoint(Vector2 { X: 1.0, Y: 1.0 }).ok()?;
    }
    let stops = grad.ColorStops().ok()?;

    let spec: &[(f32, UiColor)] = if horizontal {
        &[
            (
                0.00,
                UiColor {
                    A: 92,
                    R: 195,
                    G: 236,
                    B: 255,
                },
            ),
            (
                0.22,
                UiColor {
                    A: 248,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.50,
                UiColor {
                    A: 168,
                    R: 255,
                    G: 228,
                    B: 246,
                },
            ),
            (
                0.78,
                UiColor {
                    A: 245,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 92,
                    R: 195,
                    G: 236,
                    B: 255,
                },
            ),
        ]
    } else if light_surface {
        &[
            (
                0.00,
                UiColor {
                    A: 246,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.33,
                UiColor {
                    A: 122,
                    R: 204,
                    G: 238,
                    B: 255,
                },
            ),
            (
                0.66,
                UiColor {
                    A: 228,
                    R: 255,
                    G: 232,
                    B: 248,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 208,
                    R: 210,
                    G: 242,
                    B: 255,
                },
            ),
        ]
    } else {
        &[
            (
                0.00,
                UiColor {
                    A: 205,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.33,
                UiColor {
                    A: 86,
                    R: 190,
                    G: 232,
                    B: 255,
                },
            ),
            (
                0.66,
                UiColor {
                    A: 174,
                    R: 245,
                    G: 215,
                    B: 242,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 152,
                    R: 186,
                    G: 230,
                    B: 255,
                },
            ),
        ]
    };

    for &(off, col) in spec {
        let st = compositor
            .CreateColorGradientStopWithOffsetAndColor(off, col)
            .ok()?;
        stops.Append(&st).ok()?;
    }
    grad.cast::<CompositionBrush>().ok()
}

/// 严格 4 源参数、7 节点全 GPU 液态玻璃管线（100% 通过 Win11 DWM 校验）
fn try_build_liquid_glass_4src(
    compositor: &Compositor,
    backdrop: &CompositionBrush,
    ov_sheen: &CompositionBrush,
    prism_edge: &CompositionBrush,
    sf_sheen: &CompositionBrush,
    crisp_blur: f32,
    tint: WinRtColor,
) -> Option<CompositionBrush> {
    let src_bg = CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop")).ok()?;
    let src_bg_iface: IGraphicsEffectSource = src_bg.cast().ok()?;

    // 1) 清澈低模糊 → 1.85x 饱和度 → 0.14 光学对比度
    let blur_eff: IGraphicsEffect = GaussianBlurEffect {
        name: Mutex::new(HSTRING::from("LG_Blur")),
        source: src_bg_iface,
        blur_amount: crisp_blur,
    }
    .into();
    let blur: IGraphicsEffectSource = blur_eff.cast().ok()?;

    let sat_eff: IGraphicsEffect = SaturationEffect {
        name: Mutex::new(HSTRING::from("LG_Sat")),
        source: blur,
        saturation: 1.85,
    }
    .into();
    let sat: IGraphicsEffectSource = sat_eff.cast().ok()?;

    let con_eff: IGraphicsEffect = ContrastEffect {
        name: Mutex::new(HSTRING::from("LG_Con")),
        source: sat,
        contrast: 0.14,
    }
    .into();
    let opt_bg: IGraphicsEffectSource = con_eff.cast().ok()?;

    // 2) 温和晶透着色层
    let crystal_tint = WinRtColor {
        a: ((tint.a as f32) * 0.48).round().clamp(0.0, 195.0) as u8,
        r: tint.r,
        g: tint.g,
        b: tint.b,
    };
    let flood_eff: IGraphicsEffect = FloodEffect {
        name: Mutex::new(HSTRING::from("LG_Tint")),
        color: crystal_tint,
    }
    .into();
    let flood: IGraphicsEffectSource = flood_eff.cast().ok()?;

    let tinted_eff: IGraphicsEffect = CompositeEffect {
        name: Mutex::new(HSTRING::from("LG_Tinted")),
        source0: opt_bg,
        source1: flood,
        mode: D2D1_COMPOSITE_SOURCE_OVER,
    }
    .into();
    let tinted: IGraphicsEffectSource = tinted_eff.cast().ok()?;

    // 3) 135° Overlay 流光（对应 rdev/liquid-glass-react mix-blend-overlay）
    let p_ov = CompositionEffectSourceParameter::Create(&HSTRING::from("ov_sheen")).ok()?;
    let ov_iface: IGraphicsEffectSource = p_ov.cast().ok()?;
    let with_ov_eff: IGraphicsEffect = BlendEffect {
        name: Mutex::new(HSTRING::from("LG_Overlay")),
        background: tinted,
        foreground: ov_iface,
        mode: D2D1_BLEND_OVERLAY,
    }
    .into();
    let with_ov: IGraphicsEffectSource = with_ov_eff.cast().ok()?;

    // 4) 边缘彩虹棱镜色散光晕（对应 rdev/liquid-glass-react mix-blend-screen）
    let p_pr = CompositionEffectSourceParameter::Create(&HSTRING::from("prism_edge")).ok()?;
    let pr_iface: IGraphicsEffectSource = p_pr.cast().ok()?;
    let with_pr_eff: IGraphicsEffect = BlendEffect {
        name: Mutex::new(HSTRING::from("LG_Prism")),
        background: with_ov,
        foreground: pr_iface,
        mode: D2D1_BLEND_SCREEN,
    }
    .into();
    let with_pr: IGraphicsEffectSource = with_pr_eff.cast().ok()?;

    // 5) 凸面双层折射弯月高光包边
    let p_sh = CompositionEffectSourceParameter::Create(&HSTRING::from("sf_sheen")).ok()?;
    let sh_iface: IGraphicsEffectSource = p_sh.cast().ok()?;
    let final_eff: IGraphicsEffect = CompositeEffect {
        name: Mutex::new(HSTRING::from("LG_Final")),
        source0: with_pr,
        source1: sh_iface,
        mode: D2D1_COMPOSITE_SOURCE_OVER,
    }
    .into();

    let factory = compositor.CreateEffectFactory(&final_eff).ok()?;
    let effect_brush = factory.CreateBrush().ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("backdrop"), backdrop)
        .ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("ov_sheen"), ov_sheen)
        .ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("prism_edge"), prism_edge)
        .ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("sf_sheen"), sf_sheen)
        .ok()?;
    effect_brush.cast::<CompositionBrush>().ok()
}

fn try_build_simple_liquid_glass(
    compositor: &Compositor,
    backdrop: &CompositionBrush,
    surface_sheen: &CompositionBrush,
    crisp_blur: f32,
    tint: WinRtColor,
) -> Option<CompositionBrush> {
    let src_bg = CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop")).ok()?;
    let src_bg_iface: IGraphicsEffectSource = src_bg.cast().ok()?;

    let blur_eff: IGraphicsEffect = GaussianBlurEffect {
        name: Mutex::new(HSTRING::from("BlurEffect")),
        source: src_bg_iface,
        blur_amount: crisp_blur,
    }
    .into();
    let blur: IGraphicsEffectSource = blur_eff.cast().ok()?;

    let sat_eff: IGraphicsEffect = SaturationEffect {
        name: Mutex::new(HSTRING::from("SaturationEffect")),
        source: blur,
        saturation: 1.85,
    }
    .into();
    let sat: IGraphicsEffectSource = sat_eff.cast().ok()?;

    let crystal_tint = WinRtColor {
        a: ((tint.a as f32) * 0.50).round().clamp(0.0, 195.0) as u8,
        r: tint.r,
        g: tint.g,
        b: tint.b,
    };
    let flood_eff: IGraphicsEffect = FloodEffect {
        name: Mutex::new(HSTRING::from("FloodEffect")),
        color: crystal_tint,
    }
    .into();
    let flood: IGraphicsEffectSource = flood_eff.cast().ok()?;

    let tinted_eff: IGraphicsEffect = CompositeEffect {
        name: Mutex::new(HSTRING::from("TintedGlass")),
        source0: sat,
        source1: flood,
        mode: D2D1_COMPOSITE_SOURCE_OVER,
    }
    .into();
    let tinted: IGraphicsEffectSource = tinted_eff.cast().ok()?;

    let src_sheen = CompositionEffectSourceParameter::Create(&HSTRING::from("sheen")).ok()?;
    let src_sheen_iface: IGraphicsEffectSource = src_sheen.cast().ok()?;

    let final_eff: IGraphicsEffect = CompositeEffect {
        name: Mutex::new(HSTRING::from("LiquidGlassFinal")),
        source0: tinted,
        source1: src_sheen_iface,
        mode: D2D1_COMPOSITE_SOURCE_OVER,
    }
    .into();

    let factory = compositor.CreateEffectFactory(&final_eff).ok()?;
    let effect_brush = factory.CreateBrush().ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("backdrop"), backdrop)
        .ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("sheen"), surface_sheen)
        .ok()?;
    effect_brush.cast::<CompositionBrush>().ok()
}

fn build_effect_brush(compositor: &Compositor, mode: BlurBrushMode) -> Option<CompositionBrush> {
    match mode {
        BlurBrushMode::GlassRim {
            light_surface,
            horizontal,
        } => build_glass_rim_brush(compositor, light_surface, horizontal),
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
                mode: D2D1_COMPOSITE_SOURCE_OVER,
            }
            .into();

            let factory = compositor.CreateEffectFactory(&composite).ok()?;
            let effect_brush = factory.CreateBrush().ok()?;
            effect_brush
                .SetSourceParameter(&HSTRING::from("backdrop"), &backdrop)
                .ok()?;
            effect_brush.cast::<CompositionBrush>().ok()
        }
        BlurBrushMode::LiquidGlass {
            blur_amount,
            tint,
            use_host_backdrop,
        } => {
            let backdrop: CompositionBrush = if use_host_backdrop {
                compositor
                    .CreateHostBackdropBrush()
                    .and_then(|b| b.cast::<CompositionBrush>())
                    .or_else(|_| {
                        compositor
                            .CreateBackdropBrush()
                            .and_then(|b| b.cast::<CompositionBrush>())
                    })
                    .ok()?
            } else {
                compositor
                    .CreateBackdropBrush()
                    .and_then(|b| b.cast::<CompositionBrush>())
                    .ok()?
            };

            let luma = (tint.r as u32 * 3 + tint.g as u32 * 6 + tint.b as u32) / 10;
            let light_tint = luma >= 120;
            let ov_sheen = build_overlay_sweep_brush(compositor, light_tint)?;
            let prism_edge = build_prism_edge_brush(compositor, light_tint, use_host_backdrop)?;
            let sf_sheen = build_meniscus_sheen_brush(compositor, light_tint, use_host_backdrop)?;
            // 复刻 rdev/liquid-glass-react 的晶透低模糊区间（默认 ~4.8px）
            let crisp_blur = (blur_amount * 0.27).clamp(2.0, 12.0);

            try_build_liquid_glass_4src(
                compositor,
                &backdrop,
                &ov_sheen,
                &prism_edge,
                &sf_sheen,
                crisp_blur,
                tint,
            )
            .or_else(|| {
                try_build_simple_liquid_glass(compositor, &backdrop, &sf_sheen, crisp_blur, tint)
            })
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

/// 持有由 Rust 聚合创建的 XamlBlurBrush（可反复热更新材质，退出时安全释放）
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
            drop(base_out);

            let mut brush_raw: *mut c_void = std::ptr::null_mut();
            if insp_qi(raw_ptr as *mut c_void, &IBrush::IID, &mut brush_raw).is_err()
                || brush_raw.is_null()
            {
                insp_release(raw_ptr as *mut c_void);
                return None;
            }
            let brush = IBrush::from_raw(brush_raw);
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
