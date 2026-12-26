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
const CLSID_D2D1_CONTRAST: GUID = GUID::from_u128(0xb648a78a_0ed5_4f80_a94a_8e825aca6b77);
const CLSID_D2D1_FLOOD: GUID = GUID::from_u128(0x61c23c20_ae69_4d8e_94cf_50078df638f2);
const CLSID_D2D1_COMPOSITE: GUID = GUID::from_u128(0x48fc9f51_f6ac_48f1_8b58_3b28ac46f76d);

#[derive(Clone, Copy, PartialEq)]
pub enum BlurBrushMode {
    /// 经典磨砂/亚克力：Backdrop → GaussianBlur → Tint Flood
    Frosted { blur_amount: f32, tint: WinRtColor },
    /// 苹果风液态玻璃（Liquid Glass）：
    /// Backdrop(或 HostBackdrop) → 晶透折射模糊 → 1.85x 高饱和度折射 → 光学对比度增强 → 晶透微色 → 曲面液态高光反射层
    LiquidGlass {
        blur_amount: f32,
        tint: WinRtColor,
        use_host_backdrop: bool,
    },
    /// 液态玻璃立体斜向晶透包边（左上高亮白光 → 中段通透 → 右下角冰蓝折射回光）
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

/// 苹果风凸面液态玻璃光学反射层：
/// 极细折射暗边（白底也立体清晰）→ 顶部高亮弯月面镜面反光 → 晶透光学中心 → 底部折射回光 → 玻璃厚度底边
fn build_liquid_sheen_brush(
    compositor: &Compositor,
    tint: WinRtColor,
    is_taskbar: bool,
) -> Option<CompositionBrush> {
    let grad = compositor.CreateLinearGradientBrush().ok()?;
    grad.SetMappingMode(CompositionMappingMode::Relative).ok()?;
    if is_taskbar {
        grad.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        grad.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 }).ok()?;
    } else {
        // 面板采用左上到右下的苹果曲面玻璃高光扫光
        grad.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 }).ok()?;
        grad.SetEndPoint(Vector2 { X: 0.22, Y: 1.0 }).ok()?;
    }
    let stops = grad.ColorStops().ok()?;

    let luma = (tint.r as u32 * 3 + tint.g as u32 * 6 + tint.b as u32) / 10;
    let light_tint = luma >= 120;

    let spec: &[(f32, UiColor)] = if is_taskbar {
        &[
            (
                0.00,
                UiColor {
                    A: 46,
                    R: 20,
                    G: 36,
                    B: 62,
                },
            ),
            (
                0.045,
                UiColor {
                    A: if light_tint { 196 } else { 148 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.19,
                UiColor {
                    A: if light_tint { 68 } else { 44 },
                    R: 248,
                    G: 253,
                    B: 255,
                },
            ),
            (
                0.48,
                UiColor {
                    A: 4,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.82,
                UiColor {
                    A: 24,
                    R: 218,
                    G: 240,
                    B: 255,
                },
            ),
            (
                0.955,
                UiColor {
                    A: if light_tint { 118 } else { 78 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 44,
                    R: 16,
                    G: 28,
                    B: 48,
                },
            ),
        ]
    } else {
        &[
            (
                0.00,
                UiColor {
                    A: if light_tint { 164 } else { 118 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.045,
                UiColor {
                    A: if light_tint { 54 } else { 36 },
                    R: 245,
                    G: 252,
                    B: 255,
                },
            ),
            (
                0.45,
                UiColor {
                    A: 4,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.86,
                UiColor {
                    A: 22,
                    R: 215,
                    G: 240,
                    B: 255,
                },
            ),
            (
                0.97,
                UiColor {
                    A: if light_tint { 102 } else { 68 },
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.00,
                UiColor {
                    A: 34,
                    R: 18,
                    G: 32,
                    B: 54,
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

/// 液态玻璃立体晶透高光包边（斜向面板边框 / 水平任务栏高光灯丝）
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
                0.0,
                UiColor {
                    A: 90,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.24,
                UiColor {
                    A: 242,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.52,
                UiColor {
                    A: 165,
                    R: 222,
                    G: 244,
                    B: 255,
                },
            ),
            (
                0.78,
                UiColor {
                    A: 236,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.0,
                UiColor {
                    A: 90,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
        ]
    } else if light_surface {
        &[
            (
                0.0,
                UiColor {
                    A: 242,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.45,
                UiColor {
                    A: 64,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                1.0,
                UiColor {
                    A: 198,
                    R: 215,
                    G: 240,
                    B: 255,
                },
            ),
        ]
    } else {
        &[
            (
                0.0,
                UiColor {
                    A: 185,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
            (
                0.45,
                UiColor {
                    A: 42,
                    R: 220,
                    G: 238,
                    B: 255,
                },
            ),
            (
                1.0,
                UiColor {
                    A: 140,
                    R: 186,
                    G: 226,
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

fn try_build_liquid_glass_graph(
    compositor: &Compositor,
    backdrop: &CompositionBrush,
    sheen: &CompositionBrush,
    crisp_blur: f32,
    tint: WinRtColor,
    with_contrast: bool,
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
        saturation: 1.95,
    }
    .into();
    let mut stage: IGraphicsEffectSource = sat_eff.cast().ok()?;

    if with_contrast {
        let con_eff: IGraphicsEffect = ContrastEffect {
            name: Mutex::new(HSTRING::from("ContrastEffect")),
            source: stage.clone(),
            contrast: 0.16,
        }
        .into();
        if let Ok(c_src) = con_eff.cast::<IGraphicsEffectSource>() {
            stage = c_src;
        }
    }

    // 温和的晶透着色（避免像亚克力那样发白糊掉色彩）
    let crystal_tint = WinRtColor {
        a: ((tint.a as f32) * 0.56).round().clamp(0.0, 200.0) as u8,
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
        source0: stage,
        source1: flood,
    }
    .into();
    let tinted: IGraphicsEffectSource = tinted_eff.cast().ok()?;

    // 叠加曲面液态玻璃高光反射层（顶部镜面高光 + 底部折射回光）
    let src_sheen = CompositionEffectSourceParameter::Create(&HSTRING::from("sheen")).ok()?;
    let src_sheen_iface: IGraphicsEffectSource = src_sheen.cast().ok()?;

    let final_eff: IGraphicsEffect = CompositeEffect {
        name: Mutex::new(HSTRING::from("LiquidGlassFinal")),
        source0: tinted,
        source1: src_sheen_iface,
    }
    .into();

    let factory = compositor.CreateEffectFactory(&final_eff).ok()?;
    let effect_brush = factory.CreateBrush().ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("backdrop"), backdrop)
        .ok()?;
    effect_brush
        .SetSourceParameter(&HSTRING::from("sheen"), sheen)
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
            let sheen = build_liquid_sheen_brush(compositor, tint, use_host_backdrop)?;

            // 苹果液态玻璃的核心：极清澈的光学折射模糊（默认 ~5.4px），背后景物轮廓与色泽晶莹鲜活
            let crisp_blur = (blur_amount * 0.30).clamp(2.2, 13.0);

            try_build_liquid_glass_graph(compositor, &backdrop, &sheen, crisp_blur, tint, true)
                .or_else(|| {
                    try_build_liquid_glass_graph(
                        compositor, &backdrop, &sheen, crisp_blur, tint, false,
                    )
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
