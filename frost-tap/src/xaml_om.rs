#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use windows::core::{
    interface, HRESULT, HSTRING, IInspectable, IUnknown, IUnknown_Vtbl, Interface, PCWSTR,
};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{PropertyValue, TimeSpan};
use windows::UI::Composition::Visual;
use windows::UI::Core::CoreDispatcher;
use windows::Win32::System::WinRT::RoGetActivationFactory;

/// WinRT Windows.UI.Color (A, R, G, B 内存布局，4 字节按值传递)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinRtColor {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl WinRtColor {
    pub fn from_argb(argb: u32) -> Self {
        Self {
            a: ((argb >> 24) & 0xFF) as u8,
            r: ((argb >> 16) & 0xFF) as u8,
            g: ((argb >> 8) & 0xFF) as u8,
            b: (argb & 0xFF) as u8,
        }
    }
}

pub const ACRYLIC_BACKGROUND_SOURCE_HOST_BACKDROP: i32 = 0;

/// 借用的 BSTR 原始指针（不拥有所有权，防止 Rust Drop 误释放 Explorer 的 BSTR）
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct BorrowedBstr(pub *const u16);

impl BorrowedBstr {
    pub fn to_string_lossy(self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        unsafe {
            let byte_len = *(self.0.cast::<u32>().sub(1)) as usize;
            let char_len = byte_len / 2;
            let slice = std::slice::from_raw_parts(self.0, char_len);
            String::from_utf16_lossy(slice)
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SourceInfo {
    pub file_name: BorrowedBstr,
    pub line_number: u32,
    pub column_number: u32,
    pub char_position: u32,
    pub hash: BorrowedBstr,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VisualElement {
    pub handle: u64,
    pub src_info: SourceInfo,
    pub type_name: BorrowedBstr,
    pub name: BorrowedBstr,
    pub num_children: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParentChildRelation {
    pub parent: u64,
    pub child: u64,
    pub child_index: u32,
}

pub const VISUAL_MUTATION_ADD: u32 = 0;
pub const VISUAL_MUTATION_REMOVE: u32 = 1;

/// IXamlDiagnostics (xamlOM.h)
#[interface("18C9E2B6-3F43-4116-9F2B-FF935D7770D2")]
pub unsafe trait IXamlDiagnostics: IUnknown {
    pub fn GetDispatcher(&self, pp_dispatcher: *mut *mut c_void) -> HRESULT;
    pub fn GetUiLayer(&self, pp_layer: *mut *mut c_void) -> HRESULT;
    pub fn GetApplication(&self, pp_application: *mut *mut c_void) -> HRESULT;
    pub fn GetIInspectableFromHandle(
        &self,
        instance_handle: u64,
        pp_instance: *mut Option<IInspectable>,
    ) -> HRESULT;
}

/// IVisualTreeService (xamlOM.h)
#[interface("A593B11A-D17F-48BB-8F66-83910731C8A5")]
pub unsafe trait IVisualTreeService: IUnknown {
    pub fn AdviseVisualTreeChange(&self, p_callback: *mut c_void) -> HRESULT;
    pub fn UnadviseVisualTreeChange(&self, p_callback: *mut c_void) -> HRESULT;
}

/// IVisualTreeServiceCallback (xamlOM.h)
#[interface("AA7A8931-80E4-4FEC-8F3B-553F87B4966E")]
pub unsafe trait IVisualTreeServiceCallback: IUnknown {
    pub fn OnVisualTreeChange(
        &self,
        relation: ParentChildRelation,
        element: VisualElement,
        mutation_type: u32,
    ) -> HRESULT;
}

/// IVisualTreeServiceCallback2 (xamlOM.h)
#[interface("BAD9EB88-AE77-4397-B948-5FA2DB0A19EA")]
pub unsafe trait IVisualTreeServiceCallback2: IVisualTreeServiceCallback {
    pub fn OnElementStateChanged(
        &self,
        element: u64,
        element_state: u32,
        context: PCWSTR,
    ) -> HRESULT;
}

/// Windows.UI.Xaml.Input.PointerEventHandler (WinRT delegate, slot 3 = Invoke)
#[interface("E4385929-C004-4BCF-8970-359486E39F88")]
pub unsafe trait IPointerEventHandler: IUnknown {
    pub fn Invoke(&self, sender: *mut c_void, e: *mut c_void) -> HRESULT;
}

/// Windows.UI.Xaml.IDependencyObject (slots 3..5 = IInspectable, slots 6..11 = IDependencyObject)
#[interface("5C526665-F60E-4912-AF59-5FE0680F089D")]
pub unsafe trait IDependencyObject: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn GetValue(&self, dp: *mut c_void, out: *mut *mut c_void) -> HRESULT;
    pub fn SetValue(&self, dp: *mut c_void, val: *mut c_void) -> HRESULT;
    pub fn ClearValue(&self, dp: *mut c_void) -> HRESULT;
    pub fn ReadLocalValue(&self, dp: *mut c_void, out: *mut *mut c_void) -> HRESULT;
    pub fn GetAnimationBaseValue(&self, dp: *mut c_void, out: *mut *mut c_void) -> HRESULT;
    pub fn get_Dispatcher(&self, out: *mut Option<CoreDispatcher>) -> HRESULT;
}

/// Windows.UI.Xaml.IUIElement (slots 3..5 = IInspectable, slots 6..10 = IUIElement)
#[interface("676D0BE9-B65C-41C6-BA40-58CF87F201C1")]
pub unsafe trait IUIElement: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_DesiredSize(&self, out: *mut [f32; 2]) -> HRESULT;
    pub fn get_AllowDrop(&self, out: *mut bool) -> HRESULT;
    pub fn put_AllowDrop(&self, value: bool) -> HRESULT;
    pub fn get_Opacity(&self, out: *mut f64) -> HRESULT;
    pub fn put_Opacity(&self, value: f64) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IBrush
#[interface("8806A321-1E06-422C-A1CC-01696559E021")]
pub unsafe trait IBrush: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
}

/// Windows.UI.Xaml.Shapes.IShape (slots 6..7 = get_Fill / put_Fill)
#[interface("786F2B75-9AA0-454D-AE06-A2466E37C832")]
pub unsafe trait IShape: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_Fill(&self, out: *mut Option<IBrush>) -> HRESULT;
    pub fn put_Fill(&self, value: *mut c_void) -> HRESULT;
}

/// Windows.UI.Xaml.Media.ISolidColorBrush
#[interface("9D850850-66F3-48DF-9A8F-824BD5E070AF")]
pub unsafe trait ISolidColorBrush: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_Color(&self, out: *mut WinRtColor) -> HRESULT;
    pub fn put_Color(&self, value: WinRtColor) -> HRESULT;
}

/// Windows.UI.Xaml.Media.ISolidColorBrushFactory
#[interface("D935CE0C-86F5-4DA6-8A27-B1619EF7F92B")]
pub unsafe trait ISolidColorBrushFactory: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn CreateInstanceWithColor(
        &self,
        color: WinRtColor,
        out: *mut Option<ISolidColorBrush>,
    ) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IXamlCompositionBrushBase
#[interface("03E432D9-B35C-4A79-811C-C5652004DA0E")]
pub unsafe trait IXamlCompositionBrushBase: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_FallbackColor(&self, out: *mut WinRtColor) -> HRESULT;
    pub fn put_FallbackColor(&self, value: WinRtColor) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IAcrylicBrushFactory
#[interface("81A32568-F6CC-4013-8363-928AE23B7A61")]
pub unsafe trait IAcrylicBrushFactory: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn CreateInstance(
        &self,
        base_interface: *mut c_void,
        inner_interface: *mut Option<IInspectable>,
        out: *mut Option<IAcrylicBrush>,
    ) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IAcrylicBrush
#[interface("79BBCF4E-CD66-4F1B-A8B6-CD6D2977C18D")]
pub unsafe trait IAcrylicBrush: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_BackgroundSource(&self, out: *mut i32) -> HRESULT;
    pub fn put_BackgroundSource(&self, value: i32) -> HRESULT;
    pub fn get_TintColor(&self, out: *mut WinRtColor) -> HRESULT;
    pub fn put_TintColor(&self, value: WinRtColor) -> HRESULT;
    pub fn get_TintOpacity(&self, out: *mut f64) -> HRESULT;
    pub fn put_TintOpacity(&self, value: f64) -> HRESULT;
    pub fn get_TintTransitionDuration(&self, out: *mut i64) -> HRESULT;
    pub fn put_TintTransitionDuration(&self, value: i64) -> HRESULT;
    pub fn get_AlwaysUseFallback(&self, out: *mut bool) -> HRESULT;
    pub fn put_AlwaysUseFallback(&self, value: bool) -> HRESULT;
}

/// Windows.UI.Xaml.Media.IAcrylicBrush2 (slots 6..7 = TintLuminosityOpacity)
#[interface("C9645383-B19E-5AC0-86FF-3D90506DBCDA")]
pub unsafe trait IAcrylicBrush2: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_TintLuminosityOpacity(&self, out: *mut Option<IInspectable>) -> HRESULT;
    pub fn put_TintLuminosityOpacity(&self, value: *mut c_void) -> HRESULT;
}

/// Microsoft.UI.Xaml.Media.IAcrylicBrush (WinUI 2 CBS, 实际用于 Win11 系统弹出面板)
#[interface("26861C81-72F4-5065-B144-E9EC7FCE86A9")]
pub unsafe trait IMuiAcrylicBrush: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_BackgroundSource(&self, out: *mut i32) -> HRESULT;
    pub fn put_BackgroundSource(&self, value: i32) -> HRESULT;
    pub fn get_TintColor(&self, out: *mut WinRtColor) -> HRESULT;
    pub fn put_TintColor(&self, value: WinRtColor) -> HRESULT;
    pub fn get_TintOpacity(&self, out: *mut f64) -> HRESULT;
    pub fn put_TintOpacity(&self, value: f64) -> HRESULT;
    pub fn get_TintTransitionDuration(&self, out: *mut i64) -> HRESULT;
    pub fn put_TintTransitionDuration(&self, value: i64) -> HRESULT;
    pub fn get_AlwaysUseFallback(&self, out: *mut bool) -> HRESULT;
    pub fn put_AlwaysUseFallback(&self, value: bool) -> HRESULT;
}

/// Microsoft.UI.Xaml.Media.IAcrylicBrush2 (WinUI 2 CBS, slots 6..7 = TintLuminosityOpacity)
#[interface("23FAD570-43ED-5A73-9DE7-A303553D5414")]
pub unsafe trait IMuiAcrylicBrush2: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_TintLuminosityOpacity(&self, out: *mut Option<IInspectable>) -> HRESULT;
    pub fn put_TintLuminosityOpacity(&self, value: *mut c_void) -> HRESULT;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Thickness {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Windows.UI.Xaml.Controls.IBorder (slot 10 = get_Background, slot 11 = put_Background)
#[interface("797C4539-45BD-4633-A044-BFB02EF5170F")]
pub unsafe trait IBorder: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_BorderBrush(&self, out: *mut Option<IBrush>) -> HRESULT;
    pub fn put_BorderBrush(&self, value: *mut c_void) -> HRESULT;
    pub fn get_BorderThickness(&self, out: *mut Thickness) -> HRESULT;
    pub fn put_BorderThickness(&self, value: Thickness) -> HRESULT;
    pub fn get_Background(&self, out: *mut Option<IBrush>) -> HRESULT;
    pub fn put_Background(&self, value: *mut c_void) -> HRESULT;
}

/// Windows.UI.Xaml.Controls.IPanel (slot 7 = get_Background, slot 8 = put_Background)
#[interface("A50A4BBD-8361-469C-90DA-E9A40C7474DF")]
pub unsafe trait IPanel: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn get_Children(&self, out: *mut *mut c_void) -> HRESULT;
    pub fn get_Background(&self, out: *mut Option<IBrush>) -> HRESULT;
    pub fn put_Background(&self, value: *mut c_void) -> HRESULT;
}

const IID_ICONTROL: windows::core::GUID =
    windows::core::GUID::from_u128(0xa8912263_2951_4f58_a9c5_5a134eaa7f07);
const IID_ICONTENT_PRESENTER4: windows::core::GUID =
    windows::core::GUID::from_u128(0x997b1b17_3bf8_432b_8fd9_68c7bab21f9d);

/// 通过虚表槽位读取属性 Brush（用于 IControl slot 36 与 IContentPresenter4 slot 22）
unsafe fn try_get_slot_brush(
    obj: &IInspectable,
    iid: &windows::core::GUID,
    slot: usize,
) -> Option<IBrush> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    if obj.query(iid, &mut raw).is_err() || raw.is_null() {
        return None;
    }
    let holder = IUnknown::from_raw(raw);
    let vtbl = *(raw as *const *const usize);
    let getter: unsafe extern "system" fn(*mut c_void, *mut Option<IBrush>) -> HRESULT =
        std::mem::transmute(*vtbl.add(slot));
    let mut out: Option<IBrush> = None;
    let hr = getter(raw, &mut out);
    drop(holder);
    if hr.is_ok() {
        out
    } else {
        None
    }
}

/// 通过虚表槽位设置属性 Brush（用于 IControl slot 37 与 IContentPresenter4 slot 23）
unsafe fn try_put_slot_brush(
    obj: &IInspectable,
    iid: &windows::core::GUID,
    slot: usize,
    brush_raw: *mut c_void,
) -> bool {
    let mut raw: *mut c_void = std::ptr::null_mut();
    if obj.query(iid, &mut raw).is_err() || raw.is_null() {
        return false;
    }
    let holder = IUnknown::from_raw(raw);
    let vtbl = *(raw as *const *const usize);
    let setter: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT =
        std::mem::transmute(*vtbl.add(slot));
    let hr = setter(raw, brush_raw);
    drop(holder);
    hr.is_ok()
}

/// 统一封装 Border / Panel / ContentPresenter / Control 的 Background 读写
pub enum BgTarget {
    Border(IBorder),
    Panel(IPanel),
    ContentPresenter(IInspectable),
    Control(IInspectable),
}

unsafe impl Send for BgTarget {}
unsafe impl Sync for BgTarget {}

impl BgTarget {
    pub unsafe fn from_inspectable(obj: &IInspectable) -> Option<Self> {
        if let Ok(b) = obj.cast::<IBorder>() {
            return Some(Self::Border(b));
        }
        if let Ok(p) = obj.cast::<IPanel>() {
            return Some(Self::Panel(p));
        }
        let mut raw: *mut c_void = std::ptr::null_mut();
        if obj.query(&IID_ICONTENT_PRESENTER4, &mut raw).is_ok() && !raw.is_null() {
            let _ = IUnknown::from_raw(raw);
            return Some(Self::ContentPresenter(obj.clone()));
        }
        let mut raw2: *mut c_void = std::ptr::null_mut();
        if obj.query(&IID_ICONTROL, &mut raw2).is_ok() && !raw2.is_null() {
            let _ = IUnknown::from_raw(raw2);
            return Some(Self::Control(obj.clone()));
        }
        None
    }

    pub unsafe fn get_background(&self) -> Option<IBrush> {
        let mut out: Option<IBrush> = None;
        match self {
            Self::Border(b) => {
                let _ = b.get_Background(&mut out);
                out
            }
            Self::Panel(p) => {
                let _ = p.get_Background(&mut out);
                out
            }
            Self::ContentPresenter(o) => try_get_slot_brush(o, &IID_ICONTENT_PRESENTER4, 22),
            Self::Control(o) => try_get_slot_brush(o, &IID_ICONTROL, 36),
        }
    }

    pub unsafe fn put_background(&self, brush: Option<&IBrush>) {
        let raw = brush
            .map(|b| b.as_raw())
            .unwrap_or(std::ptr::null_mut());
        match self {
            Self::Border(b) => {
                let _ = b.put_Background(raw);
            }
            Self::Panel(p) => {
                let _ = p.put_Background(raw);
            }
            Self::ContentPresenter(o) => {
                let _ = try_put_slot_brush(o, &IID_ICONTENT_PRESENTER4, 23, raw);
            }
            Self::Control(o) => {
                let _ = try_put_slot_brush(o, &IID_ICONTROL, 37, raw);
            }
        }
    }
}

/// 兼容 Windows.UI.Xaml (UWP) 与 Microsoft.UI.Xaml (WinUI 2 CBS) 两种 AcrylicBrush
pub enum AnyAcrylicBrush {
    Uwp(IAcrylicBrush),
    WinUI2(IMuiAcrylicBrush),
}

unsafe impl Send for AnyAcrylicBrush {}
unsafe impl Sync for AnyAcrylicBrush {}

impl AnyAcrylicBrush {
    pub fn raw_key(&self) -> usize {
        match self {
            Self::Uwp(b) => b.as_raw() as usize,
            Self::WinUI2(b) => b.as_raw() as usize,
        }
    }

    pub fn get_tint_opacity(&self) -> f64 {
        let mut v = 0.85f64;
        unsafe {
            match self {
                Self::Uwp(b) => {
                    let _ = b.get_TintOpacity(&mut v);
                }
                Self::WinUI2(b) => {
                    let _ = b.get_TintOpacity(&mut v);
                }
            }
        }
        v
    }

    pub fn put_tint_opacity(&self, v: f64) {
        unsafe {
            match self {
                Self::Uwp(b) => {
                    let _ = b.put_TintOpacity(v);
                }
                Self::WinUI2(b) => {
                    let _ = b.put_TintOpacity(v);
                }
            }
        }
    }

    pub fn get_tint_color(&self) -> WinRtColor {
        let mut c = WinRtColor {
            a: 255,
            r: 230,
            g: 230,
            b: 230,
        };
        unsafe {
            match self {
                Self::Uwp(b) => {
                    let _ = b.get_TintColor(&mut c);
                }
                Self::WinUI2(b) => {
                    let _ = b.get_TintColor(&mut c);
                }
            }
        }
        c
    }

    pub fn put_tint_color(&self, c: WinRtColor) {
        unsafe {
            match self {
                Self::Uwp(b) => {
                    let _ = b.put_TintColor(c);
                }
                Self::WinUI2(b) => {
                    let _ = b.put_TintColor(c);
                }
            }
        }
    }

    pub fn get_always_use_fallback(&self) -> bool {
        let mut v = false;
        unsafe {
            match self {
                Self::Uwp(b) => {
                    let _ = b.get_AlwaysUseFallback(&mut v);
                }
                Self::WinUI2(b) => {
                    let _ = b.get_AlwaysUseFallback(&mut v);
                }
            }
        }
        v
    }

    pub fn put_always_use_fallback(&self, v: bool) {
        unsafe {
            match self {
                Self::Uwp(b) => {
                    let _ = b.put_AlwaysUseFallback(v);
                }
                Self::WinUI2(b) => {
                    let _ = b.put_AlwaysUseFallback(v);
                }
            }
        }
    }

    pub fn get_luminosity_obj(&self) -> Option<IInspectable> {
        let mut out: Option<IInspectable> = None;
        match self {
            Self::Uwp(b) => {
                let ac2 = b.cast::<IAcrylicBrush2>().ok()?;
                if unsafe { ac2.get_TintLuminosityOpacity(&mut out) }.is_ok() {
                    out
                } else {
                    None
                }
            }
            Self::WinUI2(b) => {
                let ac2 = b.cast::<IMuiAcrylicBrush2>().ok()?;
                if unsafe { ac2.get_TintLuminosityOpacity(&mut out) }.is_ok() {
                    out
                } else {
                    None
                }
            }
        }
    }

    pub fn set_luminosity(&self, luminosity: Option<f64>) {
        let boxed = luminosity.and_then(|v| PropertyValue::CreateDouble(v.clamp(0.0, 1.0)).ok());
        let raw = boxed
            .as_ref()
            .map(|o| o.as_raw())
            .unwrap_or(std::ptr::null_mut());
        match self {
            Self::Uwp(b) => {
                if let Ok(ac2) = b.cast::<IAcrylicBrush2>() {
                    unsafe {
                        let _ = ac2.put_TintLuminosityOpacity(raw);
                    }
                }
            }
            Self::WinUI2(b) => {
                if let Ok(ac2) = b.cast::<IMuiAcrylicBrush2>() {
                    unsafe {
                        let _ = ac2.put_TintLuminosityOpacity(raw);
                    }
                }
            }
        }
    }

    pub fn restore_luminosity_obj(&self, orig: &Option<IInspectable>) {
        let raw = orig
            .as_ref()
            .map(|o| o.as_raw())
            .unwrap_or(std::ptr::null_mut());
        match self {
            Self::Uwp(b) => {
                if let Ok(ac2) = b.cast::<IAcrylicBrush2>() {
                    unsafe {
                        let _ = ac2.put_TintLuminosityOpacity(raw);
                    }
                }
            }
            Self::WinUI2(b) => {
                if let Ok(ac2) = b.cast::<IMuiAcrylicBrush2>() {
                    unsafe {
                        let _ = ac2.put_TintLuminosityOpacity(raw);
                    }
                }
            }
        }
    }
}

/// 尝试从任意 XAML 控件（Border / Panel / Shape / ContentPresenter / Control）提取 UWP 或 WinUI 2 AcrylicBrush
pub unsafe fn extract_acrylic_brush(obj: &IInspectable) -> Option<AnyAcrylicBrush> {
    let mut candidate: Option<IBrush> = None;
    if let Some(target) = BgTarget::from_inspectable(obj) {
        candidate = target.get_background();
    }
    if candidate.is_none() {
        if let Ok(shape) = obj.cast::<IShape>() {
            let _ = shape.get_Fill(&mut candidate);
        }
    }
    let brush = candidate?;
    if let Ok(mui) = brush.cast::<IMuiAcrylicBrush>() {
        return Some(AnyAcrylicBrush::WinUI2(mui));
    }
    if let Ok(uwp) = brush.cast::<IAcrylicBrush>() {
        return Some(AnyAcrylicBrush::Uwp(uwp));
    }
    None
}

#[allow(dead_code)]
pub fn set_acrylic_luminosity(acrylic: &IAcrylicBrush, luminosity: Option<f64>) {
    let boxed = luminosity.and_then(|v| PropertyValue::CreateDouble(v.clamp(0.0, 1.0)).ok());
    let raw = boxed
        .as_ref()
        .map(|o| o.as_raw())
        .unwrap_or(std::ptr::null_mut());
    if let Ok(ac2) = acrylic.cast::<IAcrylicBrush2>() {
        unsafe {
            let _ = ac2.put_TintLuminosityOpacity(raw);
        }
    }
}

/// Windows.UI.Xaml.Media.IVisualTreeHelperStatics (slot 10=GetChild, 11=GetChildrenCount, 12=GetParent)
const IID_VISUAL_TREE_HELPER_STATICS: windows::core::GUID =
    windows::core::GUID::from_u128(0xe75758c4_d25d_4b1d_971f_596f17f12baa);

fn get_vth_statics() -> Option<IUnknown> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Media.VisualTreeHelper");
    let factory: IInspectable = unsafe { RoGetActivationFactory(&class_name).ok()? };
    let mut raw: *mut c_void = std::ptr::null_mut();
    unsafe {
        if factory
            .query(&IID_VISUAL_TREE_HELPER_STATICS, &mut raw)
            .is_ok()
            && !raw.is_null()
        {
            Some(IUnknown::from_raw(raw))
        } else {
            None
        }
    }
}

pub unsafe fn vth_get_parent(obj: &IInspectable) -> Option<IInspectable> {
    let dep = obj.cast::<IDependencyObject>().ok()?;
    let statics = get_vth_statics()?;
    let sraw = statics.as_raw();
    let vtbl = *(sraw as *const *const usize);
    let get_parent: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut Option<IDependencyObject>,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(12));
    let mut out: Option<IDependencyObject> = None;
    if get_parent(sraw, dep.as_raw(), &mut out).is_ok() {
        out.and_then(|d| d.cast::<IInspectable>().ok())
    } else {
        None
    }
}

pub unsafe fn vth_get_children_count(obj: &IInspectable) -> i32 {
    let Ok(dep) = obj.cast::<IDependencyObject>() else {
        return 0;
    };
    let Some(statics) = get_vth_statics() else {
        return 0;
    };
    let sraw = statics.as_raw();
    let vtbl = *(sraw as *const *const usize);
    let get_cnt: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT =
        std::mem::transmute(*vtbl.add(11));
    let mut cnt = 0i32;
    if get_cnt(sraw, dep.as_raw(), &mut cnt).is_ok() {
        cnt.max(0)
    } else {
        0
    }
}

pub unsafe fn vth_get_child(obj: &IInspectable, index: i32) -> Option<IInspectable> {
    let dep = obj.cast::<IDependencyObject>().ok()?;
    let statics = get_vth_statics()?;
    let sraw = statics.as_raw();
    let vtbl = *(sraw as *const *const usize);
    let get_child: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        i32,
        *mut Option<IDependencyObject>,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(10));
    let mut out: Option<IDependencyObject> = None;
    if get_child(sraw, dep.as_raw(), index, &mut out).is_ok() {
        out.and_then(|d| d.cast::<IInspectable>().ok())
    } else {
        None
    }
}

pub fn get_runtime_class_name(obj: &IInspectable) -> String {
    obj.GetRuntimeClassName()
        .map(|h| h.to_string_lossy())
        .unwrap_or_default()
}

/// Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics (slot 6 = GetElementVisual)
#[interface("08C92B38-EC99-4C55-BC85-A1C180B27646")]
pub unsafe trait IElementCompositionPreviewStatics: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn GetElementVisual(&self, element: *mut c_void, out: *mut Option<Visual>) -> HRESULT;
}

/// Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics2 (slot 8 = SetIsTranslationEnabled)
#[interface("24148FBB-23D6-4F37-BA0C-0733E799722D")]
pub unsafe trait IElementCompositionPreviewStatics2: IUnknown {
    pub fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    pub fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    pub fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    pub fn SetImplicitShowAnimation(&self, element: *mut c_void, anim: *mut c_void) -> HRESULT;
    pub fn SetImplicitHideAnimation(&self, element: *mut c_void, anim: *mut c_void) -> HRESULT;
    pub fn SetIsTranslationEnabled(&self, element: *mut c_void, value: bool) -> HRESULT;
}

pub fn get_element_visual(ui_elem: &IUIElement) -> Option<Visual> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Hosting.ElementCompositionPreview");
    let statics: IElementCompositionPreviewStatics =
        unsafe { RoGetActivationFactory(&class_name).ok()? };
    let mut visual: Option<Visual> = None;
    let hr = unsafe { statics.GetElementVisual(ui_elem.as_raw(), &mut visual) };
    if hr.is_ok() {
        visual
    } else {
        None
    }
}

pub fn set_is_translation_enabled(ui_elem: &IUIElement, enabled: bool) -> bool {
    let class_name = HSTRING::from("Windows.UI.Xaml.Hosting.ElementCompositionPreview");
    let Ok(statics) = (unsafe { RoGetActivationFactory::<IElementCompositionPreviewStatics2>(&class_name) }) else {
        return false;
    };
    unsafe { statics.SetIsTranslationEnabled(ui_elem.as_raw(), enabled).is_ok() }
}

/// 通过 Windows.UI.Xaml.winmd 验证过的 IUIElement 虚表槽位 63 注册 PointerEntered
pub unsafe fn ui_element_add_pointer_entered(
    ui_elem: &IUIElement,
    handler: &IPointerEventHandler,
) -> Option<i64> {
    let raw = ui_elem.as_raw();
    let vtbl = *(raw as *const *const usize);
    let func: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT =
        std::mem::transmute(*vtbl.add(63));
    let mut token: i64 = 0;
    if func(raw, handler.as_raw(), &mut token).is_ok() {
        Some(token)
    } else {
        None
    }
}

/// 通过 IUIElement 虚表槽位 64 注销 PointerEntered
pub unsafe fn ui_element_remove_pointer_entered(ui_elem: &IUIElement, token: i64) {
    let raw = ui_elem.as_raw();
    let vtbl = *(raw as *const *const usize);
    let func: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT =
        std::mem::transmute(*vtbl.add(64));
    let _ = func(raw, token);
}

/// 按用户选择的动效类型在 GPU Composition Visual 上启动悬停动画：
/// 0 = 弹性跳动 (Bounce)
/// 1 = 果冻缩放 (DockZoom, macOS Dock 风格中心弹性放大 + 轻提)
/// 2 = 轻盈上浮 (FloatLift, 丝滑缓动漂浮 + 微放)
/// 3 = 趣味摇摆 (Wiggle, 灵动钟摆旋转 + 轻跃)
pub fn start_icon_hover_animation(visual: &Visual, effect_code: u32, strength_px: f32) {
    let Ok(compositor) = visual.Compositor() else {
        return;
    };
    let s = strength_px.clamp(3.0, 20.0);
    let size = visual
        .Size()
        .ok()
        .filter(|v| v.X > 4.0 && v.Y > 4.0)
        .unwrap_or(Vector2 { X: 40.0, Y: 40.0 });

    let ease_out = compositor
        .CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 1.0 }, Vector2 { X: 0.36, Y: 1.0 })
        .ok();
    let ease_in = compositor
        .CreateCubicBezierEasingFunction(
            Vector2 { X: 0.55, Y: 0.05 },
            Vector2 { X: 0.68, Y: 0.53 },
        )
        .ok();
    let ease_io = compositor
        .CreateCubicBezierEasingFunction(Vector2 { X: 0.45, Y: 0.0 }, Vector2 { X: 0.55, Y: 1.0 })
        .ok();

    match effect_code {
        1 => {
            // 果冻缩放（macOS Dock 弹性缩放 + 微提）
            let _ = visual.SetCenterPoint(Vector3 {
                X: size.X * 0.5,
                Y: size.Y * 0.68,
                Z: 0.0,
            });
            let peak = 1.0 + (0.09 + s * 0.016).clamp(0.12, 0.36);
            if let Ok(anim) = compositor.CreateVector3KeyFrameAnimation() {
                let _ = anim.SetDuration(TimeSpan {
                    Duration: 460 * 10_000,
                });
                let _ = anim.InsertKeyFrame(0.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
                let k1 = Vector3 { X: peak, Y: peak, Z: 1.0 };
                let k2 = Vector3 { X: 0.95, Y: 0.95, Z: 1.0 };
                let k3 = Vector3 { X: 1.04, Y: 1.04, Z: 1.0 };
                if let Some(ref e) = ease_out {
                    let _ = anim.InsertKeyFrameWithEasingFunction(0.32, k1, e);
                } else {
                    let _ = anim.InsertKeyFrame(0.32, k1);
                }
                if let Some(ref e) = ease_io {
                    let _ = anim.InsertKeyFrameWithEasingFunction(0.62, k2, e);
                    let _ = anim.InsertKeyFrameWithEasingFunction(0.82, k3, e);
                    let _ = anim.InsertKeyFrameWithEasingFunction(
                        1.0,
                        Vector3 { X: 1.0, Y: 1.0, Z: 1.0 },
                        e,
                    );
                } else {
                    let _ = anim.InsertKeyFrame(0.62, k2);
                    let _ = anim.InsertKeyFrame(0.82, k3);
                    let _ = anim.InsertKeyFrame(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
                }
                let _ = visual.StartAnimation(&HSTRING::from("Scale"), &anim);
            }
            if let Ok(t_anim) = compositor.CreateVector3KeyFrameAnimation() {
                let _ = t_anim.SetDuration(TimeSpan {
                    Duration: 460 * 10_000,
                });
                let _ = t_anim.InsertKeyFrame(0.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
                let lift = Vector3 {
                    X: 0.0,
                    Y: -s * 0.45,
                    Z: 0.0,
                };
                if let Some(ref e) = ease_out {
                    let _ = t_anim.InsertKeyFrameWithEasingFunction(0.32, lift, e);
                } else {
                    let _ = t_anim.InsertKeyFrame(0.32, lift);
                }
                if let Some(ref e) = ease_io {
                    let _ = t_anim.InsertKeyFrameWithEasingFunction(
                        1.0,
                        Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
                        e,
                    );
                } else {
                    let _ = t_anim.InsertKeyFrame(1.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
                }
                let _ = visual.StartAnimation(&HSTRING::from("Translation"), &t_anim);
            }
        }
        2 => {
            // 轻盈上浮（柔和漂浮停顿 + 微放大）
            let _ = visual.SetCenterPoint(Vector3 {
                X: size.X * 0.5,
                Y: size.Y * 0.5,
                Z: 0.0,
            });
            if let Ok(t_anim) = compositor.CreateVector3KeyFrameAnimation() {
                let _ = t_anim.SetDuration(TimeSpan {
                    Duration: 540 * 10_000,
                });
                let _ = t_anim.InsertKeyFrame(0.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
                let peak = Vector3 {
                    X: 0.0,
                    Y: -s,
                    Z: 0.0,
                };
                if let Some(ref e) = ease_out {
                    let _ = t_anim.InsertKeyFrameWithEasingFunction(0.34, peak, e);
                } else {
                    let _ = t_anim.InsertKeyFrame(0.34, peak);
                }
                if let Some(ref e) = ease_io {
                    let _ = t_anim.InsertKeyFrameWithEasingFunction(
                        0.58,
                        Vector3 {
                            X: 0.0,
                            Y: -s * 0.92,
                            Z: 0.0,
                        },
                        e,
                    );
                    let _ = t_anim.InsertKeyFrameWithEasingFunction(
                        1.0,
                        Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
                        e,
                    );
                } else {
                    let _ = t_anim.InsertKeyFrame(1.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
                }
                let _ = visual.StartAnimation(&HSTRING::from("Translation"), &t_anim);
            }
            if let Ok(s_anim) = compositor.CreateVector3KeyFrameAnimation() {
                let _ = s_anim.SetDuration(TimeSpan {
                    Duration: 540 * 10_000,
                });
                let sc = 1.0 + (s * 0.008).clamp(0.05, 0.14);
                let _ = s_anim.InsertKeyFrame(0.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
                if let Some(ref e) = ease_out {
                    let _ = s_anim.InsertKeyFrameWithEasingFunction(
                        0.36,
                        Vector3 { X: sc, Y: sc, Z: 1.0 },
                        e,
                    );
                } else {
                    let _ = s_anim.InsertKeyFrame(0.36, Vector3 { X: sc, Y: sc, Z: 1.0 });
                }
                if let Some(ref e) = ease_io {
                    let _ = s_anim.InsertKeyFrameWithEasingFunction(
                        1.0,
                        Vector3 { X: 1.0, Y: 1.0, Z: 1.0 },
                        e,
                    );
                } else {
                    let _ = s_anim.InsertKeyFrame(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
                }
                let _ = visual.StartAnimation(&HSTRING::from("Scale"), &s_anim);
            }
        }
        3 => {
            // 趣味摇摆（灵动钟摆微摇 + 轻跃）
            let _ = visual.SetCenterPoint(Vector3 {
                X: size.X * 0.5,
                Y: size.Y * 0.5,
                Z: 0.0,
            });
            let deg = (s * 1.45).clamp(6.0, 22.0);
            if let Ok(r_anim) = compositor.CreateScalarKeyFrameAnimation() {
                let _ = r_anim.SetDuration(TimeSpan {
                    Duration: 480 * 10_000,
                });
                let _ = r_anim.InsertKeyFrame(0.0, 0.0);
                if let Some(ref e) = ease_io {
                    let _ = r_anim.InsertKeyFrameWithEasingFunction(0.18, -deg, e);
                    let _ = r_anim.InsertKeyFrameWithEasingFunction(0.42, deg * 0.85, e);
                    let _ = r_anim.InsertKeyFrameWithEasingFunction(0.66, -deg * 0.45, e);
                    let _ = r_anim.InsertKeyFrameWithEasingFunction(0.84, deg * 0.20, e);
                    let _ = r_anim.InsertKeyFrameWithEasingFunction(1.0, 0.0, e);
                } else {
                    let _ = r_anim.InsertKeyFrame(0.18, -deg);
                    let _ = r_anim.InsertKeyFrame(0.42, deg * 0.85);
                    let _ = r_anim.InsertKeyFrame(0.66, -deg * 0.45);
                    let _ = r_anim.InsertKeyFrame(1.0, 0.0);
                }
                let _ = visual.StartAnimation(&HSTRING::from("RotationAngleInDegrees"), &r_anim);
            }
            if let Ok(t_anim) = compositor.CreateVector3KeyFrameAnimation() {
                let _ = t_anim.SetDuration(TimeSpan {
                    Duration: 420 * 10_000,
                });
                let _ = t_anim.InsertKeyFrame(0.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
                let _ = t_anim.InsertKeyFrame(
                    0.35,
                    Vector3 {
                        X: 0.0,
                        Y: -s * 0.38,
                        Z: 0.0,
                    },
                );
                let _ = t_anim.InsertKeyFrame(1.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
                let _ = visual.StartAnimation(&HSTRING::from("Translation"), &t_anim);
            }
        }
        _ => {
            // 默认 0：经典弹性跳动（Translation.Y 双回弹）
            let Ok(anim) = compositor.CreateVector3KeyFrameAnimation() else {
                return;
            };
            let h = -s;
            let _ = anim.SetDuration(TimeSpan {
                Duration: 420 * 10_000,
            });
            let _ = anim.InsertKeyFrame(0.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
            if let Some(ref e) = ease_out {
                let _ =
                    anim.InsertKeyFrameWithEasingFunction(0.30, Vector3 { X: 0.0, Y: h, Z: 0.0 }, e);
            } else {
                let _ = anim.InsertKeyFrame(0.30, Vector3 { X: 0.0, Y: h, Z: 0.0 });
            }
            if let Some(ref e) = ease_in {
                let _ = anim.InsertKeyFrameWithEasingFunction(
                    0.62,
                    Vector3 {
                        X: 0.0,
                        Y: 1.4,
                        Z: 0.0,
                    },
                    e,
                );
            } else {
                let _ = anim.InsertKeyFrame(0.62, Vector3 { X: 0.0, Y: 1.4, Z: 0.0 });
            }
            if let Some(ref e) = ease_out {
                let _ = anim.InsertKeyFrameWithEasingFunction(
                    0.80,
                    Vector3 {
                        X: 0.0,
                        Y: h * 0.28,
                        Z: 0.0,
                    },
                    e,
                );
            } else {
                let _ = anim.InsertKeyFrame(
                    0.80,
                    Vector3 {
                        X: 0.0,
                        Y: h * 0.28,
                        Z: 0.0,
                    },
                );
            }
            if let Some(ref e) = ease_io {
                let _ = anim.InsertKeyFrameWithEasingFunction(
                    1.0,
                    Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
                    e,
                );
            } else {
                let _ = anim.InsertKeyFrame(1.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
            }
            let _ = visual.StartAnimation(&HSTRING::from("Translation"), &anim);
        }
    }
}

pub fn stop_icon_animations(visual: &Visual) {
    let prop_t = HSTRING::from("Translation");
    let _ = visual.StopAnimation(&prop_t);
    if let Ok(props) = visual.Properties() {
        let _ = props.InsertVector3(&prop_t, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 });
    }
    let _ = visual.StopAnimation(&HSTRING::from("Scale"));
    let _ = visual.SetScale(Vector3 {
        X: 1.0,
        Y: 1.0,
        Z: 1.0,
    });
    let _ = visual.StopAnimation(&HSTRING::from("RotationAngleInDegrees"));
    let _ = visual.SetRotationAngleInDegrees(0.0);
}

pub fn create_solid_color_brush(color: WinRtColor) -> Option<ISolidColorBrush> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Media.SolidColorBrush");
    let factory: ISolidColorBrushFactory = unsafe { RoGetActivationFactory(&class_name).ok()? };
    let mut brush: Option<ISolidColorBrush> = None;
    let hr = unsafe { factory.CreateInstanceWithColor(color, &mut brush) };
    if hr.is_ok() {
        brush
    } else {
        None
    }
}

pub fn create_acrylic_brush(argb: u32) -> Option<IAcrylicBrush> {
    let class_name = HSTRING::from("Windows.UI.Xaml.Media.AcrylicBrush");
    let factory: IAcrylicBrushFactory = unsafe { RoGetActivationFactory(&class_name).ok()? };
    let mut inner: Option<IInspectable> = None;
    let mut acrylic: Option<IAcrylicBrush> = None;
    let hr = unsafe { factory.CreateInstance(std::ptr::null_mut(), &mut inner, &mut acrylic) };
    if hr.is_ok() {
        if let Some(ref a) = acrylic {
            update_acrylic_brush(a, argb);
        }
        acrylic
    } else {
        None
    }
}

pub fn update_acrylic_brush(acrylic: &IAcrylicBrush, argb: u32) {
    let c = WinRtColor::from_argb(argb);
    let opaque_rgb = WinRtColor {
        a: 255,
        r: c.r,
        g: c.g,
        b: c.b,
    };
    let tint_opacity = (c.a as f64 / 255.0).clamp(0.0, 1.0);
    unsafe {
        let _ = acrylic.put_BackgroundSource(ACRYLIC_BACKGROUND_SOURCE_HOST_BACKDROP);
        let _ = acrylic.put_TintColor(opaque_rgb);
        let _ = acrylic.put_TintOpacity(tint_opacity);
        let _ = acrylic.put_TintTransitionDuration(0);
        let _ = acrylic.put_AlwaysUseFallback(false);
    }
    if let Ok(base) = acrylic.cast::<IXamlCompositionBrushBase>() {
        unsafe {
            let _ = base.put_FallbackColor(opaque_rgb);
        }
    }
}
