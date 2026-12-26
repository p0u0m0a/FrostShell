use frost_shared::{
    to_wide_null, AppConfig, FlyoutKind, IconHoverEffect, SceneKind, TaskbarStyle,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DRAW_TEXT_FORMAT,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, SRCCOPY,
    TRANSPARENT,
};

pub const LOGICAL_W: i32 = 720;
pub const LOGICAL_H: i32 = 552;
const SIDEBAR_W: i32 = 180;

/// 6 组精选美学预设色彩（可直接一键应用到任务栏或任意系统面板）
pub const COLOR_PRESETS: [u32; 6] = [
    0x00F3_F3F3, // 霜白
    0x00D8_ECFF, // 冰蓝
    0x0018_1A20, // 极夜
    0x002A_2240, // 星紫
    0x0018_332E, // 冷翠
    0x0033_2820, // 暖咖
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Taskbar = 0,
    Flyouts = 1,
    General = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderId {
    TaskbarAlpha,
    FlyoutAlpha,
    FlyoutBlur,
    BounceHeight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitAction {
    Nav(NavTab),
    ScenePill(SceneKind),
    SceneEnableToggle,
    TaskbarStyleChip(TaskbarStyle),
    ShowLineToggle,
    TaskbarColorPick,
    TaskbarColorPreset(u32),
    FlyoutPill(FlyoutKind),
    FlyoutEnableToggle,
    FlyoutStyleChip(TaskbarStyle),
    FlyoutApplyAll,
    FlyoutColorPick,
    FlyoutColorPreset(u32),
    BounceEnableToggle,
    IconHoverEffectChip(IconHoverEffect),
    DynamicEnableToggle,
    AutostartToggle,
    Slider(SliderId),
    CleanConflict,
    ReconnectTap,
    ResetDefault,
    SaveConfig,
    HideToTray,
}

#[derive(Debug, Clone, Copy)]
pub struct HitRegion {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub action: HitAction,
    pub enabled: bool,
    pub track_x: i32,
    pub track_w: i32,
}

impl HitRegion {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// RGBA 颜色（0xAARRGGBB）
#[derive(Clone, Copy)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_rgb_u32(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
            a: 255,
        }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub const fn to_colorref(self) -> COLORREF {
        COLORREF(((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32))
    }

    pub const fn to_bgra_u32(self) -> u32 {
        ((self.a as u32) << 24)
            | ((self.r as u32) << 16)
            | ((self.g as u32) << 8)
            | (self.b as u32)
    }
}

#[derive(Clone, Copy)]
pub struct FluentTheme {
    pub is_dark: bool,
    pub sidebar_bg: Color,
    pub canvas_bg: Color,
    pub card_bg: Color,
    pub card_border: Color,
    pub divider: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_text: Color,
    pub accent_soft: Color,
    pub accent_soft_border: Color,
    pub pill_bg: Color,
    pub pill_hover: Color,
    pub btn_bg: Color,
    pub btn_hover: Color,
    pub btn_border: Color,
    pub track_bg: Color,
    pub thumb_bg: Color,
    pub success_bg: Color,
    pub success_fg: Color,
    pub success_dot: Color,
    pub warn_bg: Color,
    pub warn_fg: Color,
    pub warn_dot: Color,
    pub warn_border: Color,
}

impl FluentTheme {
    pub fn for_system(light: bool) -> Self {
        if light {
            Self {
                is_dark: false,
                sidebar_bg: Color::rgb(236, 241, 248),
                canvas_bg: Color::rgb(246, 248, 252),
                card_bg: Color::rgb(255, 255, 255),
                card_border: Color::rgb(226, 232, 242),
                divider: Color::rgb(234, 238, 245),
                text_primary: Color::rgb(22, 28, 40),
                text_secondary: Color::rgb(92, 104, 124),
                text_muted: Color::rgb(138, 148, 166),
                accent: Color::rgb(0, 103, 192),
                accent_hover: Color::rgb(20, 118, 204),
                accent_text: Color::rgb(255, 255, 255),
                accent_soft: Color::rgb(231, 243, 255),
                accent_soft_border: Color::rgb(156, 203, 247),
                pill_bg: Color::rgb(240, 243, 249),
                pill_hover: Color::rgb(229, 235, 245),
                btn_bg: Color::rgb(255, 255, 255),
                btn_hover: Color::rgb(242, 246, 252),
                btn_border: Color::rgb(212, 220, 232),
                track_bg: Color::rgb(214, 221, 233),
                thumb_bg: Color::rgb(255, 255, 255),
                success_bg: Color::rgb(232, 247, 239),
                success_fg: Color::rgb(14, 122, 62),
                success_dot: Color::rgb(22, 163, 74),
                warn_bg: Color::rgb(254, 243, 226),
                warn_fg: Color::rgb(180, 83, 9),
                warn_dot: Color::rgb(234, 88, 12),
                warn_border: Color::rgb(248, 204, 146),
            }
        } else {
            Self {
                is_dark: true,
                sidebar_bg: Color::rgb(24, 28, 36),
                canvas_bg: Color::rgb(31, 36, 46),
                card_bg: Color::rgb(40, 46, 58),
                card_border: Color::rgb(56, 64, 80),
                divider: Color::rgb(50, 58, 72),
                text_primary: Color::rgb(242, 246, 252),
                text_secondary: Color::rgb(158, 170, 190),
                text_muted: Color::rgb(112, 124, 144),
                accent: Color::rgb(76, 194, 255),
                accent_hover: Color::rgb(104, 204, 255),
                accent_text: Color::rgb(14, 22, 34),
                accent_soft: Color::rgb(32, 54, 76),
                accent_soft_border: Color::rgb(58, 112, 158),
                pill_bg: Color::rgb(48, 55, 69),
                pill_hover: Color::rgb(58, 66, 82),
                btn_bg: Color::rgb(48, 55, 69),
                btn_hover: Color::rgb(60, 68, 84),
                btn_border: Color::rgb(72, 82, 100),
                track_bg: Color::rgb(68, 78, 96),
                thumb_bg: Color::rgb(242, 246, 252),
                success_bg: Color::rgb(23, 52, 39),
                success_fg: Color::rgb(74, 222, 128),
                success_dot: Color::rgb(34, 197, 94),
                warn_bg: Color::rgb(62, 42, 22),
                warn_fg: Color::rgb(251, 191, 36),
                warn_dot: Color::rgb(245, 158, 11),
                warn_border: Color::rgb(122, 82, 34),
            }
        }
    }
}

/// 应用 Windows 11 圆角窗口、沉浸式深浅色模式及无缝标题栏配色
pub fn apply_win11_window_chrome(hwnd: HWND, theme: &FluentTheme) {
    unsafe {
        let dark_val: i32 = if theme.is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(20), // DWMWA_USE_IMMERSIVE_DARK_MODE
            &dark_val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let corner_pref: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
            &corner_pref as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let caption_cr = theme.canvas_bg.to_colorref().0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(35), // DWMWA_CAPTION_COLOR
            &caption_cr as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let text_cr = theme.text_primary.to_colorref().0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(36), // DWMWA_TEXT_COLOR
            &text_cr as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

pub struct FluentFonts {
    pub title: HFONT,
    pub brand: HFONT,
    pub body: HFONT,
    pub body_bold: HFONT,
    pub small: HFONT,
    pub mono: HFONT,
}

impl FluentFonts {
    pub fn create(dpi: u32) -> Self {
        let dpi_f = if dpi > 0 { dpi as f32 } else { 96.0 };
        let make = |face: &str, pt: f32, weight: i32| unsafe {
            let name = to_wide_null(face);
            let h = -((pt * dpi_f / 72.0).round() as i32);
            CreateFontW(
                h,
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
                PCWSTR(name.as_ptr()),
            )
        };
        let ui = "Microsoft YaHei UI";
        Self {
            title: make(ui, 14.5, FW_BOLD.0 as i32),
            brand: make(ui, 12.0, FW_BOLD.0 as i32),
            body: make(ui, 9.0, FW_NORMAL.0 as i32),
            body_bold: make(ui, 9.0, FW_SEMIBOLD.0 as i32),
            small: make(ui, 8.0, FW_NORMAL.0 as i32),
            mono: make("Consolas", 9.5, FW_SEMIBOLD.0 as i32),
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            for f in [
                self.title,
                self.brand,
                self.body,
                self.body_bold,
                self.small,
                self.mono,
            ] {
                if !f.is_invalid() {
                    let _ = DeleteObject(f);
                }
            }
        }
    }
}

/// 延迟文本绘制队列：先一次性渲染全部抗锯齿 SDF 图形，再用原生 ClearType 绘制全部文字
struct TextCmd {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    text: String,
    color: Color,
    font_kind: FontKind,
    flags: DRAW_TEXT_FORMAT,
}

#[derive(Clone, Copy)]
enum FontKind {
    Title,
    Brand,
    Body,
    BodyBold,
    Small,
    Mono,
}

struct Canvas<'a> {
    buf: &'a mut [u32],
    w: i32,
    h: i32,
    scale: f32,
    texts: Vec<TextCmd>,
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl<'a> Canvas<'a> {
    fn new(buf: &'a mut [u32], w: i32, h: i32, scale: f32) -> Self {
        Self {
            buf,
            w,
            h,
            scale,
            texts: Vec::with_capacity(64),
        }
    }

    #[inline]
    fn sc(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    #[inline]
    fn scf(&self, v: f32) -> f32 {
        v * self.scale
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, c: Color, cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let alpha = (c.a as f32 / 255.0) * cov;
        if alpha <= 0.002 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        if alpha >= 0.998 {
            self.buf[idx] = c.with_alpha(255).to_bgra_u32();
            return;
        }
        let dst = self.buf[idx];
        let dr = ((dst >> 16) & 0xFF) as f32;
        let dg = ((dst >> 8) & 0xFF) as f32;
        let db = (dst & 0xFF) as f32;
        let inv = 1.0 - alpha;
        let nr = (c.r as f32 * alpha + dr * inv).round().clamp(0.0, 255.0) as u32;
        let ng = (c.g as f32 * alpha + dg * inv).round().clamp(0.0, 255.0) as u32;
        let nb = (c.b as f32 * alpha + db * inv).round().clamp(0.0, 255.0) as u32;
        self.buf[idx] = 0xFF00_0000 | (nr << 16) | (ng << 8) | nb;
    }

    fn fill_rect_px(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        if c.a == 255 {
            let v = c.to_bgra_u32();
            for py in y0..y1 {
                let row = (py * self.w) as usize;
                self.buf[row + x0 as usize..row + x1 as usize].fill(v);
            }
        } else {
            for py in y0..y1 {
                for px in x0..x1 {
                    self.blend_px(px, py, c, 1.0);
                }
            }
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        let px = self.sc(x);
        let py = self.sc(y);
        let pw = self.sc(w).max(1);
        let ph = self.sc(h).max(1);
        self.fill_rect_px(px, py, pw, ph, c);
    }

    fn fill_rrect_px(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let bx = w * 0.5;
        let by = h * 0.5;
        let x0 = (x.floor() as i32 - 1).max(0);
        let y0 = (y.floor() as i32 - 1).max(0);
        let x1 = ((x + w).ceil() as i32 + 1).min(self.w);
        let y1 = ((y + h).ceil() as i32 + 1).min(self.h);
        for py in y0..y1 {
            let fy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let fx = px as f32 + 0.5 - cx;
                let d = sd_rounded_box(fx, fy, bx, by, r);
                if d < 0.75 {
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    self.blend_px(px, py, c, cov);
                }
            }
        }
    }

    fn stroke_rrect_px(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        thickness: f32,
        c: Color,
    ) {
        let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let bx = w * 0.5;
        let by = h * 0.5;
        let x0 = (x.floor() as i32 - 1).max(0);
        let y0 = (y.floor() as i32 - 1).max(0);
        let x1 = ((x + w).ceil() as i32 + 1).min(self.w);
        let y1 = ((y + h).ceil() as i32 + 1).min(self.h);
        let half_t = thickness * 0.5;
        for py in y0..y1 {
            let fy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let fx = px as f32 + 0.5 - cx;
                let d = sd_rounded_box(fx, fy, bx - half_t, by - half_t, (r - half_t).max(0.0));
                let ring = d.abs() - half_t;
                if ring < 0.75 {
                    let cov = (0.5 - ring).clamp(0.0, 1.0);
                    self.blend_px(px, py, c, cov);
                }
            }
        }
    }

    fn fill_rrect(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, c: Color) {
        self.fill_rrect_px(
            self.scf(x as f32),
            self.scf(y as f32),
            self.scf(w as f32),
            self.scf(h as f32),
            self.scf(r),
            c,
        );
    }

    fn stroke_rrect(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, thickness: f32, c: Color) {
        self.stroke_rrect_px(
            self.scf(x as f32),
            self.scf(y as f32),
            self.scf(w as f32),
            self.scf(h as f32),
            self.scf(r),
            (thickness * self.scale).max(1.0),
            c,
        );
    }

    /// 带柔和底部微阴影的 Win11 Fluent 卡片
    fn draw_card(&mut self, x: i32, y: i32, w: i32, h: i32, theme: &FluentTheme) {
        if !theme.is_dark {
            // 柔和的 2 层微投影（极克制，符合 Win11 Fluent 层次）
            self.fill_rrect_px(
                self.scf(x as f32),
                self.scf((y + 2) as f32),
                self.scf(w as f32),
                self.scf(h as f32),
                self.scf(10.0),
                Color::rgba(15, 25, 45, 11),
            );
            self.fill_rrect_px(
                self.scf(x as f32),
                self.scf((y + 1) as f32),
                self.scf(w as f32),
                self.scf(h as f32),
                self.scf(10.0),
                Color::rgba(15, 25, 45, 9),
            );
        }
        self.fill_rrect(x, y, w, h, 10.0, theme.card_bg);
        self.stroke_rrect(x, y, w, h, 10.0, 1.0, theme.card_border);
    }

    fn fill_circle_px(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        let x0 = ((cx - r).floor() as i32 - 1).max(0);
        let y0 = ((cy - r).floor() as i32 - 1).max(0);
        let x1 = ((cx + r).ceil() as i32 + 1).min(self.w);
        let y1 = ((cy + r).ceil() as i32 + 1).min(self.h);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - r;
                if d < 0.75 {
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    self.blend_px(px, py, c, cov);
                }
            }
        }
    }

    fn stroke_circle_px(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, c: Color) {
        let half_t = thickness * 0.5;
        let x0 = ((cx - r - half_t).floor() as i32 - 1).max(0);
        let y0 = ((cy - r - half_t).floor() as i32 - 1).max(0);
        let x1 = ((cx + r + half_t).ceil() as i32 + 1).min(self.w);
        let y1 = ((cy + r + half_t).ceil() as i32 + 1).min(self.h);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = ((dx * dx + dy * dy).sqrt() - r).abs() - half_t;
                if d < 0.75 {
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    self.blend_px(px, py, c, cov);
                }
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        self.fill_circle_px(self.scf(cx), self.scf(cy), self.scf(r), c);
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, c: Color) {
        self.stroke_circle_px(
            self.scf(cx),
            self.scf(cy),
            self.scf(r),
            (thickness * self.scale).max(1.0),
            c,
        );
    }

    /// 渲染高精度的 FrostShell 霜壳冰蓝玻璃图标
    fn draw_brand_icon(&mut self, x: i32, y: i32, size: i32) {
        let px0 = self.sc(x);
        let py0 = self.sc(y);
        let ps = self.sc(size);
        let s = ps as f32 / 32.0;

        for ly in 0..ps {
            for lx in 0..ps {
                let fx = (lx as f32 + 0.5) / s;
                let fy = (ly as f32 + 0.5) / s;
                let dist = sd_rounded_box(fx - 16.0, fy - 16.0, 14.2, 14.2, 7.2);
                let cov = ((0.5 - dist) * s * 0.85).clamp(0.0, 1.0);
                if cov <= 0.002 {
                    continue;
                }
                let t = ((fx + fy) / 64.0).clamp(0.0, 1.0);
                let mut r = lerp_f(32.0, 14.0, t);
                let mut g = lerp_f(126.0, 204.0, t);
                let mut b = lerp_f(245.0, 232.0, t);

                if fy < 19.5 && dist < -1.2 {
                    let glass = ((19.5 - fy) / 18.0).clamp(0.0, 1.0) * 0.28;
                    r = lerp_f(r, 255.0, glass);
                    g = lerp_f(g, 255.0, glass);
                    b = lerp_f(b, 255.0, glass);
                }

                let bar_dist = sd_rounded_box(fx - 16.0, fy - 23.2, 10.2, 3.1, 2.2);
                if bar_dist < 0.6 {
                    let bar_cov = ((0.5 - bar_dist) * s * 0.85).clamp(0.0, 1.0);
                    r = lerp_f(r, 245.0, bar_cov * 0.92);
                    g = lerp_f(g, 250.0, bar_cov * 0.94);
                    b = lerp_f(b, 255.0, bar_cov * 0.97);
                }

                for cx in [11.5f32, 16.0, 20.5] {
                    let dx = fx - cx;
                    let dy = fy - 23.2;
                    let d = (dx * dx + dy * dy).sqrt() - 1.3;
                    if d < 0.6 {
                        let dot_cov = ((0.5 - d) * s * 0.85).clamp(0.0, 1.0);
                        r = lerp_f(r, 18.0, dot_cov);
                        g = lerp_f(g, 92.0, dot_cov);
                        b = lerp_f(b, 212.0, dot_cov);
                    }
                }

                if dist > -1.4 && dist < 0.0 {
                    r = lerp_f(r, 255.0, 0.28);
                    g = lerp_f(g, 255.0, 0.28);
                    b = lerp_f(b, 255.0, 0.28);
                }

                self.blend_px(
                    px0 + lx,
                    py0 + ly,
                    Color::rgb(r.round() as u8, g.round() as u8, b.round() as u8),
                    cov,
                );
            }
        }
    }

    /// 侧边栏矢量小图标（任务栏 / 系统面板 / 动效与常规）
    fn draw_nav_icon(&mut self, tab: NavTab, x: i32, y: i32, c: Color) {
        match tab {
            NavTab::Taskbar => {
                // 显示器外框 + 底部任务栏胶囊
                self.stroke_rrect(x, y + 1, 16, 13, 3.0, 1.3, c);
                self.fill_rrect(x + 2, y + 9, 12, 3, 1.2, c);
            }
            NavTab::Flyouts => {
                // 双层叠加浮动卡片图标
                self.stroke_rrect(x + 4, y, 12, 10, 2.5, 1.3, c.with_alpha(170));
                self.fill_rrect(x, y + 4, 12, 10, 2.5, c.with_alpha(55));
                self.stroke_rrect(x, y + 4, 12, 10, 2.5, 1.3, c);
            }
            NavTab::General => {
                // 两条现代微调滑块
                self.fill_rrect(x, y + 3, 16, 2, 1.0, c.with_alpha(180));
                self.fill_circle(x as f32 + 5.5, y as f32 + 4.0, 2.8, c);
                self.fill_rrect(x, y + 10, 16, 2, 1.0, c.with_alpha(180));
                self.fill_circle(x as f32 + 11.0, y as f32 + 11.0, 2.8, c);
            }
        }
    }

    /// Win11 Fluent 药丸开关（42 x 22）
    fn draw_toggle(
        &mut self,
        x: i32,
        y: i32,
        checked: bool,
        hovered: bool,
        enabled: bool,
        theme: &FluentTheme,
    ) {
        let w = 42;
        let h = 22;
        if checked {
            let bg = if !enabled {
                theme.accent.with_alpha(110)
            } else if hovered {
                theme.accent_hover
            } else {
                theme.accent
            };
            self.fill_rrect(x, y, w, h, 11.0, bg);
            let thumb_r = if hovered && enabled { 7.4 } else { 6.6 };
            self.fill_circle(
                x as f32 + w as f32 - 11.0,
                y as f32 + 11.0,
                thumb_r,
                theme.accent_text,
            );
        } else {
            let bg = if hovered && enabled {
                theme.pill_hover
            } else {
                theme.pill_bg
            };
            let border = if !enabled {
                theme.card_border
            } else if hovered {
                theme.text_secondary
            } else {
                theme.text_muted
            };
            self.fill_rrect(x, y, w, h, 11.0, bg);
            self.stroke_rrect(x, y, w, h, 11.0, 1.2, border);
            let thumb_r = if hovered && enabled { 6.6 } else { 5.8 };
            self.fill_circle(
                x as f32 + 11.0,
                y as f32 + 11.0,
                thumb_r,
                if enabled {
                    theme.text_secondary
                } else {
                    theme.text_muted
                },
            );
        }
    }

    /// Win11 Fluent 现代平滑滑块
    fn draw_slider(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        min: i32,
        max: i32,
        val: i32,
        hovered: bool,
        dragging: bool,
        enabled: bool,
        theme: &FluentTheme,
    ) {
        let cy = y as f32 + 11.0;
        let track_h = 4.0;
        let pad = 9.0;
        let tx = x as f32 + pad;
        let tw = (w as f32 - pad * 2.0).max(10.0);
        let frac = if max > min {
            ((val - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = tw * frac;
        let knob_x = tx + fill_w;

        // 轨道底色
        self.fill_rrect_px(
            self.scf(tx),
            self.scf(cy - track_h * 0.5),
            self.scf(tw),
            self.scf(track_h),
            self.scf(2.0),
            theme.track_bg,
        );

        // 左侧已激活进度条
        if fill_w > 1.0 {
            let active_c = if enabled {
                theme.accent
            } else {
                theme.text_muted.with_alpha(120)
            };
            self.fill_rrect_px(
                self.scf(tx),
                self.scf(cy - track_h * 0.5),
                self.scf(fill_w),
                self.scf(track_h),
                self.scf(2.0),
                active_c,
            );
        }

        // 外圆白底 + 微阴影 + 蓝色内芯
        if !theme.is_dark && enabled {
            self.fill_circle(knob_x, cy + 1.0, 9.2, Color::rgba(15, 25, 45, 26));
        }
        self.fill_circle(knob_x, cy, 8.6, theme.thumb_bg);
        self.stroke_circle(
            knob_x,
            cy,
            8.6,
            1.0,
            if enabled {
                theme.btn_border
            } else {
                theme.card_border
            },
        );

        let inner_r = if dragging {
            4.2
        } else if hovered && enabled {
            5.6
        } else {
            4.8
        };
        let inner_c = if enabled {
            if hovered || dragging {
                theme.accent_hover
            } else {
                theme.accent
            }
        } else {
            theme.text_muted.with_alpha(140)
        };
        self.fill_circle(knob_x, cy, inner_r, inner_c);
    }

    fn draw_pill(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: &str,
        selected: bool,
        hovered: bool,
        dot: Option<Color>,
        theme: &FluentTheme,
    ) {
        let (bg, border, fg, font) = if selected {
            (
                theme.accent_soft,
                Some(theme.accent_soft_border),
                theme.accent,
                FontKind::BodyBold,
            )
        } else if hovered {
            (theme.pill_hover, None, theme.text_primary, FontKind::Body)
        } else {
            (theme.pill_bg, None, theme.text_secondary, FontKind::Body)
        };
        self.fill_rrect(x, y, w, h, 7.0, bg);
        if let Some(bc) = border {
            self.stroke_rrect(x, y, w, h, 7.0, 1.0, bc);
        }
        if let Some(dc) = dot {
            self.fill_circle(x as f32 + 10.5, y as f32 + h as f32 * 0.5, 2.8, dc);
            self.text(
                x + 15,
                y,
                w - 19,
                h,
                label,
                fg,
                font,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        } else {
            self.text(
                x + 2,
                y,
                w - 4,
                h,
                label,
                fg,
                font,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
    }

    fn draw_button(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: &str,
        variant: BtnVariant,
        hovered: bool,
        enabled: bool,
        theme: &FluentTheme,
    ) {
        let (bg, border, fg, font) = match variant {
            BtnVariant::Primary => {
                let b = if !enabled {
                    theme.accent.with_alpha(110)
                } else if hovered {
                    theme.accent_hover
                } else {
                    theme.accent
                };
                (b, None, theme.accent_text, FontKind::BodyBold)
            }
            BtnVariant::Secondary => {
                let b = if hovered && enabled {
                    theme.btn_hover
                } else {
                    theme.btn_bg
                };
                let f = if enabled {
                    theme.text_primary
                } else {
                    theme.text_muted
                };
                (b, Some(theme.btn_border), f, FontKind::Body)
            }
            BtnVariant::Warning => {
                let b = if hovered {
                    theme.warn_border.with_alpha(120)
                } else {
                    theme.warn_bg
                };
                (b, Some(theme.warn_border), theme.warn_fg, FontKind::BodyBold)
            }
        };
        self.fill_rrect(x, y, w, h, 6.5, bg);
        if let Some(bc) = border {
            self.stroke_rrect(x, y, w, h, 6.5, 1.0, bc);
        }
        self.text(
            x + 4,
            y,
            w - 8,
            h,
            label,
            fg,
            font,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }

    fn text(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: impl Into<String>,
        color: Color,
        font_kind: FontKind,
        flags: DRAW_TEXT_FORMAT,
    ) {
        self.texts.push(TextCmd {
            x: self.sc(x),
            y: self.sc(y),
            w: self.sc(w),
            h: self.sc(h),
            text: text.into(),
            color,
            font_kind,
            flags,
        });
    }

    unsafe fn flush_texts(&self, mem_dc: HDC, fonts: &FluentFonts) {
        SetBkMode(mem_dc, TRANSPARENT);
        for cmd in &self.texts {
            let font = match cmd.font_kind {
                FontKind::Title => fonts.title,
                FontKind::Brand => fonts.brand,
                FontKind::Body => fonts.body,
                FontKind::BodyBold => fonts.body_bold,
                FontKind::Small => fonts.small,
                FontKind::Mono => fonts.mono,
            };
            SelectObject(mem_dc, font);
            SetTextColor(mem_dc, cmd.color.to_colorref());
            let mut rc = RECT {
                left: cmd.x,
                top: cmd.y,
                right: cmd.x + cmd.w,
                bottom: cmd.y + cmd.h,
            };
            let mut wide = to_wide_null(&cmd.text);
            let len = wide.len().saturating_sub(1);
            DrawTextW(mem_dc, &mut wide[..len], &mut rc, cmd.flags);
        }
    }
}

#[derive(Clone, Copy)]
enum BtnVariant {
    Primary,
    Secondary,
    Warning,
}

/// 渲染页面所需的只读状态快照
pub struct RenderView<'a> {
    pub config: &'a AppConfig,
    pub active_tab: NavTab,
    pub selected_scene: SceneKind,
    pub selected_flyout: FlyoutKind,
    pub hovered: Option<HitAction>,
    pub dragging_slider: Option<SliderId>,
    pub autostart_on: bool,
    pub is_win11: bool,
    pub win_build: u32,
    pub tap_connected: bool,
    pub tap_bg_count: u32,
    pub tap_icon_count: u32,
    pub tap_hosts: usize,
    pub tap_last_hr: u32,
    pub conflict_exe: Option<&'a str>,
    pub footer_toast: Option<&'a str>,
    pub theme: FluentTheme,
}

/// 完整绘制 Fluent 设置窗口并输出本帧交互命中区域列表（双缓冲零闪烁）
pub unsafe fn paint_fluent_window(
    hdc: HDC,
    client_w: i32,
    client_h: i32,
    scale: f32,
    fonts: &FluentFonts,
    view: &RenderView<'_>,
) -> Vec<HitRegion> {
    let mut hits = Vec::with_capacity(40);
    if client_w <= 0 || client_h <= 0 {
        return hits;
    }

    let mem_dc = CreateCompatibleDC(hdc);
    if mem_dc.is_invalid() {
        return hits;
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: client_w,
            biHeight: -client_h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) else {
        let _ = DeleteDC(mem_dc);
        return hits;
    };
    if bits_ptr.is_null() {
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem_dc);
        return hits;
    }

    let old_bmp = SelectObject(mem_dc, dib);
    let total_px = (client_w as usize) * (client_h as usize);
    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, total_px);

    let mut cv = Canvas::new(pixels, client_w, client_h, scale);
    draw_all(&mut cv, view, &mut hits);
    cv.flush_texts(mem_dc, fonts);

    let _ = BitBlt(hdc, 0, 0, client_w, client_h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(dib);
    let _ = DeleteDC(mem_dc);

    hits
}

fn push_hit(
    hits: &mut Vec<HitRegion>,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    action: HitAction,
    enabled: bool,
) {
    let sc = |v: i32| (v as f32 * scale).round() as i32;
    hits.push(HitRegion {
        x: sc(x),
        y: sc(y),
        w: sc(w),
        h: sc(h),
        action,
        enabled,
        track_x: 0,
        track_w: 0,
    });
}

fn push_slider_hit(
    hits: &mut Vec<HitRegion>,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: SliderId,
    enabled: bool,
) {
    let sc = |v: i32| (v as f32 * scale).round() as i32;
    hits.push(HitRegion {
        x: sc(x),
        y: sc(y),
        w: sc(w),
        h: sc(h),
        action: HitAction::Slider(id),
        enabled,
        track_x: sc(x + 9),
        track_w: sc(w - 18).max(10),
    });
}

fn draw_all(cv: &mut Canvas<'_>, view: &RenderView<'_>, hits: &mut Vec<HitRegion>) {
    let t = &view.theme;
    let scale = cv.scale;

    // 1. 整体背景：右侧主画布 + 左侧柔雾导航栏 + 垂直细分割线
    cv.fill_rect_px(0, 0, cv.w, cv.h, t.canvas_bg);
    cv.fill_rect(0, 0, SIDEBAR_W, LOGICAL_H, t.sidebar_bg);
    cv.fill_rect(SIDEBAR_W, 0, 1, LOGICAL_H, t.divider);

    // 2. 侧边栏品牌区
    cv.draw_brand_icon(18, 20, 34);
    cv.text(
        60,
        19,
        112,
        22,
        "FrostShell",
        t.text_primary,
        FontKind::Brand,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        60,
        39,
        112,
        16,
        "霜壳 · v1.4.1",
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.fill_rect(18, 68, SIDEBAR_W - 36, 1, t.divider);

    // 3. 侧边栏导航项
    let nav_items = [
        (NavTab::Taskbar, "任务栏外观"),
        (NavTab::Flyouts, "系统面板"),
        (NavTab::General, "动效与常规"),
    ];
    for (idx, (tab, label)) in nav_items.iter().enumerate() {
        let ny = 82 + (idx as i32) * 44;
        let selected = view.active_tab == *tab;
        let hovered = view.hovered == Some(HitAction::Nav(*tab));
        if selected {
            cv.fill_rrect(12, ny, SIDEBAR_W - 24, 38, 7.0, t.card_bg);
            cv.stroke_rrect(12, ny, SIDEBAR_W - 24, 38, 7.0, 1.0, t.card_border);
            // Win11 标志性左侧蓝色药丸指示条
            cv.fill_rrect(14, ny + 9, 3, 20, 1.5, t.accent);
        } else if hovered {
            cv.fill_rrect(12, ny, SIDEBAR_W - 24, 38, 7.0, t.pill_hover);
        }
        let icon_c = if selected { t.accent } else { t.text_secondary };
        cv.draw_nav_icon(*tab, 26, ny + 11, icon_c);
        cv.text(
            52,
            ny,
            96,
            38,
            *label,
            if selected {
                t.text_primary
            } else {
                t.text_secondary
            },
            if selected {
                FontKind::BodyBold
            } else {
                FontKind::Body
            },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if *tab == NavTab::Flyouts {
            let active_cnt = FlyoutKind::ALL
                .iter()
                .filter(|&&k| view.config.flyouts.get(k).is_active())
                .count();
            cv.fill_rrect(140, ny + 10, 20, 18, 9.0, t.accent_soft);
            cv.text(
                140,
                ny + 10,
                20,
                18,
                format!("{active_cnt}"),
                t.accent,
                FontKind::Small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        } else if *tab == NavTab::General && view.conflict_exe.is_some() {
            cv.fill_circle(152.0, (ny + 19) as f32, 4.0, t.warn_dot);
        }
        push_hit(
            hits,
            scale,
            12,
            ny,
            SIDEBAR_W - 24,
            38,
            HitAction::Nav(*tab),
            true,
        );
    }

    // 4. 侧边栏左下角实时状态卡片
    let has_conflict = view.conflict_exe.is_some();
    let card_y = 396;
    cv.fill_rrect(
        12,
        card_y,
        SIDEBAR_W - 24,
        92,
        9.0,
        if has_conflict { t.warn_bg } else { t.card_bg },
    );
    cv.stroke_rrect(
        12,
        card_y,
        SIDEBAR_W - 24,
        92,
        9.0,
        1.0,
        if has_conflict {
            t.warn_border
        } else {
            t.card_border
        },
    );
    let (dot_c, badge_txt, badge_fg) = if has_conflict {
        (t.warn_dot, "检测到冲突", t.warn_fg)
    } else if !view.is_win11 {
        (t.success_dot, "Win10 引擎就绪", t.success_fg)
    } else if view.tap_connected {
        (t.success_dot, "TAP 已挂载", t.success_fg)
    } else {
        (t.warn_dot, "TAP 等待连接", t.warn_fg)
    };
    cv.fill_circle(25.0, (card_y + 20) as f32, 3.6, dot_c);
    cv.text(
        34,
        card_y + 10,
        126,
        20,
        badge_txt,
        badge_fg,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    let line1 = if let Some(exe) = view.conflict_exe {
        format!("冲突：{exe}")
    } else if view.is_win11 {
        format!("Win11 Build {}", view.win_build)
    } else {
        format!("Win10 Build {}", view.win_build)
    };
    let line2 = if has_conflict {
        "点击「清理冲突」修复".to_string()
    } else if view.is_win11 {
        format!(
            "背景 {} · 图标 {} · 宿主 {}",
            view.tap_bg_count, view.tap_icon_count, view.tap_hosts
        )
    } else {
        "WCA 任务栏引擎运行中".to_string()
    };
    cv.text(
        22,
        card_y + 36,
        136,
        18,
        line1,
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    cv.text(
        22,
        card_y + 58,
        136,
        18,
        line2,
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );

    // 侧边栏底部「隐藏到托盘」按钮
    let hide_hov = view.hovered == Some(HitAction::HideToTray);
    cv.draw_button(
        12,
        502,
        SIDEBAR_W - 24,
        34,
        "隐藏到托盘",
        BtnVariant::Secondary,
        hide_hov,
        true,
        t,
    );
    push_hit(
        hits,
        scale,
        12,
        502,
        SIDEBAR_W - 24,
        34,
        HitAction::HideToTray,
        true,
    );

    // 5. 右侧当前分页内容
    match view.active_tab {
        NavTab::Taskbar => draw_taskbar_page(cv, view, hits),
        NavTab::Flyouts => draw_flyouts_page(cv, view, hits),
        NavTab::General => draw_general_page(cv, view, hits),
    }

    // 6. 右侧底部常驻操作栏
    cv.fill_rect(SIDEBAR_W + 1, 494, LOGICAL_W - SIDEBAR_W - 1, 1, t.divider);
    let toast = view
        .footer_toast
        .unwrap_or("✓ 修改实时生效并自动保存");
    cv.text(
        204,
        504,
        246,
        32,
        toast,
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );

    let reset_hov = view.hovered == Some(HitAction::ResetDefault);
    cv.draw_button(
        456,
        505,
        74,
        30,
        "恢复默认",
        BtnVariant::Secondary,
        reset_hov,
        true,
        t,
    );
    push_hit(hits, scale, 456, 505, 74, 30, HitAction::ResetDefault, true);

    let clean_hov = view.hovered == Some(HitAction::CleanConflict);
    cv.draw_button(
        538,
        505,
        76,
        30,
        "清理冲突",
        if has_conflict {
            BtnVariant::Warning
        } else {
            BtnVariant::Secondary
        },
        clean_hov,
        true,
        t,
    );
    push_hit(hits, scale, 538, 505, 76, 30, HitAction::CleanConflict, true);

    let save_hov = view.hovered == Some(HitAction::SaveConfig);
    cv.draw_button(
        622,
        505,
        74,
        30,
        "保存配置",
        BtnVariant::Primary,
        save_hov,
        true,
        t,
    );
    push_hit(hits, scale, 622, 505, 74, 30, HitAction::SaveConfig, true);
}

fn scene_short_label(s: SceneKind) -> &'static str {
    match s {
        SceneKind::Desktop => "桌面常规",
        SceneKind::Maximized => "最大化",
        SceneKind::Fullscreen => "全屏应用",
        SceneKind::StartMenu => "开始菜单",
        SceneKind::SearchMenu => "搜索面板",
        SceneKind::BatterySaver => "省电模式",
    }
}

fn flyout_short_label(k: FlyoutKind) -> &'static str {
    match k {
        FlyoutKind::Overflow => "溢出托盘",
        FlyoutKind::StartMenu => "开始菜单",
        FlyoutKind::ControlCenter => "控制中心",
        FlyoutKind::Notifications => "通知日历",
        FlyoutKind::InputSwitcher => "键盘布局",
    }
}

fn style_short_label(st: TaskbarStyle) -> &'static str {
    match st {
        TaskbarStyle::Normal => "系统原色",
        TaskbarStyle::Clear => "完全透明",
        TaskbarStyle::Blur => "毛玻璃",
        TaskbarStyle::Acrylic => "亚克力",
        TaskbarStyle::LiquidGlass => "液态玻璃",
        TaskbarStyle::Opaque => "纯色填充",
    }
}

fn draw_color_row(
    cv: &mut Canvas<'_>,
    y: i32,
    argb: u32,
    uses_color: bool,
    pick_action: HitAction,
    preset_fn: fn(u32) -> HitAction,
    view: &RenderView<'_>,
    hits: &mut Vec<HitRegion>,
) {
    let t = &view.theme;
    let scale = cv.scale;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    let rgb = argb & 0x00FF_FFFF;

    cv.text(
        222,
        y,
        70,
        28,
        "混合颜色",
        if uses_color {
            t.text_primary
        } else {
            t.text_muted
        },
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    // 圆角色块预览
    let sw_hov = view.hovered == Some(pick_action);
    cv.fill_rrect(
        296,
        y + 2,
        38,
        24,
        6.0,
        Color::rgb(r, g, b).with_alpha(if uses_color { 255 } else { 110 }),
    );
    cv.stroke_rrect(
        296,
        y + 2,
        38,
        24,
        6.0,
        if sw_hov && uses_color { 1.5 } else { 1.0 },
        if sw_hov && uses_color {
            t.accent
        } else {
            t.btn_border
        },
    );
    push_hit(hits, scale, 296, y + 2, 38, 24, pick_action, uses_color);

    // 十六进制色值
    cv.text(
        342,
        y,
        68,
        28,
        format!("#{r:02X}{g:02X}{b:02X}"),
        if uses_color {
            t.text_secondary
        } else {
            t.text_muted
        },
        FontKind::Mono,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    // 「自定义...」按钮
    cv.draw_button(
        412,
        y,
        76,
        28,
        "自定义...",
        BtnVariant::Secondary,
        sw_hov,
        uses_color,
        t,
    );
    push_hit(hits, scale, 412, y, 76, 28, pick_action, uses_color);

    // 6 颗精选快捷预设色点
    for (i, &preset_rgb) in COLOR_PRESETS.iter().enumerate() {
        let cx = 514.0 + (i as f32) * 29.0;
        let cy = (y + 14) as f32;
        let act = preset_fn(preset_rgb);
        let hov = view.hovered == Some(act);
        let selected = uses_color && rgb == preset_rgb;
        if selected || (hov && uses_color) {
            cv.stroke_circle(
                cx,
                cy,
                11.0,
                1.5,
                if selected { t.accent } else { t.text_muted },
            );
        }
        cv.fill_circle(
            cx,
            cy,
            8.2,
            Color::from_rgb_u32(preset_rgb).with_alpha(if uses_color { 255 } else { 100 }),
        );
        cv.stroke_circle(cx, cy, 8.2, 1.0, t.card_border);
        push_hit(
            hits,
            scale,
            (cx - 12.0) as i32,
            y + 2,
            24,
            24,
            act,
            uses_color,
        );
    }
}

fn draw_taskbar_page(cv: &mut Canvas<'_>, view: &RenderView<'_>, hits: &mut Vec<HitRegion>) {
    let t = &view.theme;
    let scale = cv.scale;
    let scene = view.selected_scene;
    let (enabled, app) = view.config.scene_appearance(scene);

    // 页眉
    cv.text(
        204,
        18,
        360,
        26,
        "任务栏外观",
        t.text_primary,
        FontKind::Title,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        204,
        45,
        492,
        18,
        "为不同桌面场景独立配置透明、毛玻璃、亚克力磨砂或纯色效果",
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    // 6 场景胶囊选择器（6*77 + 5*6 = 492px 精确对齐卡片宽度）
    let pill_w = 77;
    let gap = 6;
    for (i, &sc_kind) in SceneKind::ALL.iter().enumerate() {
        let px = 204 + (i as i32) * (pill_w + gap);
        let (sc_on, _) = view.config.scene_appearance(sc_kind);
        let act = HitAction::ScenePill(sc_kind);
        cv.draw_pill(
            px,
            72,
            pill_w,
            30,
            scene_short_label(sc_kind),
            sc_kind == scene,
            view.hovered == Some(act),
            if sc_on { Some(t.success_dot) } else { None },
            t,
        );
        push_hit(hits, scale, px, 72, pill_w, 30, act, true);
    }

    // 卡片 1：规则与材质
    cv.draw_card(204, 114, 492, 178, t);

    // Row 1: 启用此场景规则
    let can_toggle_scene = scene != SceneKind::Desktop;
    cv.text(
        222,
        126,
        260,
        20,
        format!("启用「{}」规则", scene.display_name()),
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        222,
        146,
        360,
        16,
        if can_toggle_scene {
            "进入该场景时自动切换为下方配置的透明材质"
        } else {
            "默认桌面基础规则始终开启，未命中其他场景时生效"
        },
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_toggle(
        636,
        134,
        enabled,
        view.hovered == Some(HitAction::SceneEnableToggle),
        can_toggle_scene,
        t,
    );
    push_hit(
        hits,
        scale,
        632,
        130,
        50,
        30,
        HitAction::SceneEnableToggle,
        can_toggle_scene,
    );

    cv.fill_rect(222, 170, 456, 1, t.divider);

    // Row 2: 6 种材质快捷胶囊（6*71 + 5*6 = 456px 精确对齐）
    cv.text(
        222,
        179,
        180,
        20,
        "透明材质样式",
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    let chip_w = 71;
    let chip_gap = 6;
    for (i, &st) in TaskbarStyle::ALL.iter().enumerate() {
        let cx = 222 + (i as i32) * (chip_w + chip_gap);
        let act = HitAction::TaskbarStyleChip(st);
        cv.draw_pill(
            cx,
            204,
            chip_w,
            30,
            style_short_label(st),
            app.style == st,
            view.hovered == Some(act),
            None,
            t,
        );
        push_hit(hits, scale, cx, 204, chip_w, 30, act, true);
    }

    cv.fill_rect(222, 244, 456, 1, t.divider);

    // Row 3: 顶部细线开关
    let line_en = app.style != TaskbarStyle::Normal;
    cv.text(
        222,
        254,
        320,
        24,
        "显示 Win11 任务栏顶部边框细线",
        if line_en { t.text_primary } else { t.text_muted },
        FontKind::Body,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_toggle(
        636,
        255,
        app.show_line,
        view.hovered == Some(HitAction::ShowLineToggle),
        line_en,
        t,
    );
    push_hit(
        hits,
        scale,
        632,
        251,
        50,
        30,
        HitAction::ShowLineToggle,
        line_en,
    );

    // 卡片 2：混合颜色与不透明度
    cv.draw_card(204, 304, 492, 174, t);
    let uses_color = matches!(
        app.style,
        TaskbarStyle::Acrylic | TaskbarStyle::LiquidGlass | TaskbarStyle::Opaque
    );

    draw_color_row(
        cv,
        320,
        app.color,
        uses_color,
        HitAction::TaskbarColorPick,
        HitAction::TaskbarColorPreset,
        view,
        hits,
    );

    cv.fill_rect(222, 362, 456, 1, t.divider);

    // 不透明度滑块
    let alpha = app.alpha() as i32;
    let pct = ((alpha as f32 / 255.0) * 100.0).round() as u32;
    cv.text(
        222,
        374,
        140,
        20,
        "不透明度",
        if uses_color {
            t.text_primary
        } else {
            t.text_muted
        },
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        540,
        374,
        138,
        20,
        format!("{alpha}  ({pct}%)"),
        if uses_color { t.accent } else { t.text_muted },
        FontKind::Mono,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_slider(
        222,
        400,
        456,
        0,
        255,
        alpha,
        view.hovered == Some(HitAction::Slider(SliderId::TaskbarAlpha)),
        view.dragging_slider == Some(SliderId::TaskbarAlpha),
        uses_color,
        t,
    );
    push_slider_hit(
        hits,
        scale,
        222,
        398,
        456,
        26,
        SliderId::TaskbarAlpha,
        uses_color,
    );

    cv.text(
        222,
        444,
        456,
        18,
        "提示：液态玻璃自带镜面高光反射与晶透高光线；亚克力/液态玻璃/纯色均支持自定义调色。",
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}

fn draw_flyouts_page(cv: &mut Canvas<'_>, view: &RenderView<'_>, hits: &mut Vec<HitRegion>) {
    let t = &view.theme;
    let scale = cv.scale;
    let kind = view.selected_flyout;
    let rule = view.config.flyouts.get(kind);

    // 页眉 + 右侧「同步到全部面板」按钮
    cv.text(
        204,
        18,
        340,
        26,
        "系统面板定制",
        t.text_primary,
        FontKind::Title,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        204,
        45,
        360,
        18,
        "5 处 Win11 系统弹出面板均可单独定制样式、颜色与模糊强度",
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_button(
        578,
        24,
        118,
        30,
        "同步到全部面板",
        BtnVariant::Secondary,
        view.hovered == Some(HitAction::FlyoutApplyAll),
        true,
        t,
    );
    push_hit(
        hits,
        scale,
        578,
        24,
        118,
        30,
        HitAction::FlyoutApplyAll,
        true,
    );

    // 5 面板胶囊选择器（5*92 + 4*8 = 492px 精确对齐卡片宽度）
    let pill_w = 92;
    let gap = 8;
    for (i, &fk) in FlyoutKind::ALL.iter().enumerate() {
        let px = 204 + (i as i32) * (pill_w + gap);
        let active = view.config.flyouts.get(fk).is_active();
        let act = HitAction::FlyoutPill(fk);
        cv.draw_pill(
            px,
            72,
            pill_w,
            30,
            flyout_short_label(fk),
            fk == kind,
            view.hovered == Some(act),
            if active { Some(t.success_dot) } else { None },
            t,
        );
        push_hit(hits, scale, px, 72, pill_w, 30, act, true);
    }

    // 卡片 1：启用开关与材质样式
    cv.draw_card(204, 114, 492, 130, t);
    cv.text(
        222,
        126,
        350,
        20,
        format!("启用「{}」美化", kind.display_name()),
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        222,
        146,
        360,
        16,
        "关闭后该面板立即还原为 Windows 11 系统原生背景",
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_toggle(
        636,
        134,
        rule.enabled,
        view.hovered == Some(HitAction::FlyoutEnableToggle),
        true,
        t,
    );
    push_hit(
        hits,
        scale,
        632,
        130,
        50,
        30,
        HitAction::FlyoutEnableToggle,
        true,
    );

    cv.fill_rect(222, 170, 456, 1, t.divider);

    cv.text(
        222,
        179,
        180,
        20,
        "面板材质样式",
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    let chip_w = 71;
    let chip_gap = 6;
    for (i, &st) in TaskbarStyle::ALL.iter().enumerate() {
        let cx = 222 + (i as i32) * (chip_w + chip_gap);
        let act = HitAction::FlyoutStyleChip(st);
        cv.draw_pill(
            cx,
            204,
            chip_w,
            30,
            style_short_label(st),
            rule.style == st,
            view.hovered == Some(act),
            None,
            t,
        );
        push_hit(hits, scale, cx, 204, chip_w, 30, act, true);
    }

    // 卡片 2：色彩、不透明度与模糊强度
    cv.draw_card(204, 256, 492, 222, t);
    let uses_color = matches!(
        rule.style,
        TaskbarStyle::Acrylic | TaskbarStyle::LiquidGlass | TaskbarStyle::Opaque
    );
    let uses_blur = matches!(
        rule.style,
        TaskbarStyle::Blur | TaskbarStyle::Acrylic | TaskbarStyle::LiquidGlass
    );

    draw_color_row(
        cv,
        272,
        rule.color,
        uses_color,
        HitAction::FlyoutColorPick,
        HitAction::FlyoutColorPreset,
        view,
        hits,
    );

    cv.fill_rect(222, 314, 456, 1, t.divider);

    // 不透明度滑块
    let alpha = rule.alpha() as i32;
    let pct = ((alpha as f32 / 255.0) * 100.0).round() as u32;
    cv.text(
        222,
        326,
        140,
        20,
        "底色不透明度",
        if uses_color {
            t.text_primary
        } else {
            t.text_muted
        },
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        540,
        326,
        138,
        20,
        format!("{alpha}  ({pct}%)"),
        if uses_color { t.accent } else { t.text_muted },
        FontKind::Mono,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_slider(
        222,
        352,
        456,
        0,
        255,
        alpha,
        view.hovered == Some(HitAction::Slider(SliderId::FlyoutAlpha)),
        view.dragging_slider == Some(SliderId::FlyoutAlpha),
        uses_color,
        t,
    );
    push_slider_hit(
        hits,
        scale,
        222,
        350,
        456,
        26,
        SliderId::FlyoutAlpha,
        uses_color,
    );

    cv.fill_rect(222, 390, 456, 1, t.divider);

    // 高斯模糊强度滑块
    let blur = rule.blur_radius.clamp(4, 40) as i32;
    cv.text(
        222,
        402,
        160,
        20,
        "GPU 高斯模糊强度",
        if uses_blur {
            t.text_primary
        } else {
            t.text_muted
        },
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        540,
        402,
        138,
        20,
        format!("{blur} px"),
        if uses_blur { t.accent } else { t.text_muted },
        FontKind::Mono,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_slider(
        222,
        428,
        456,
        4,
        40,
        blur,
        view.hovered == Some(HitAction::Slider(SliderId::FlyoutBlur)),
        view.dragging_slider == Some(SliderId::FlyoutBlur),
        uses_blur,
        t,
    );
    push_slider_hit(
        hits,
        scale,
        222,
        426,
        456,
        26,
        SliderId::FlyoutBlur,
        uses_blur,
    );
}

fn draw_general_page(cv: &mut Canvas<'_>, view: &RenderView<'_>, hits: &mut Vec<HitRegion>) {
    let t = &view.theme;
    let scale = cv.scale;

    // 页眉
    cv.text(
        204,
        18,
        360,
        26,
        "动效与常规",
        t.text_primary,
        FontKind::Title,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        204,
        45,
        492,
        18,
        "任务栏悬停交互动效、场景自动切换、开机自启与冲突诊断维护",
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    // 卡片 1：交互动效与常规行为
    cv.draw_card(204, 74, 492, 258, t);

    // Row 1: 悬停图标交互动效开关
    let bounce_en = view.config.icon_bounce_enabled;
    cv.text(
        222,
        86,
        340,
        20,
        "鼠标悬停任务栏图标交互动效",
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        222,
        106,
        370,
        16,
        "Win11 GPU 硬件加速，鼠标滑过任务栏图标时触发灵动反馈",
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_toggle(
        636,
        94,
        bounce_en,
        view.hovered == Some(HitAction::BounceEnableToggle),
        true,
        t,
    );
    push_hit(
        hits,
        scale,
        632,
        90,
        50,
        30,
        HitAction::BounceEnableToggle,
        true,
    );

    // Row 2: 4 种动效风格快捷胶囊（4*108 + 3*8 = 456px 精确对齐）
    let eff_w = 108;
    let eff_gap = 8;
    for (i, &eff) in IconHoverEffect::ALL.iter().enumerate() {
        let ex = 222 + (i as i32) * (eff_w + eff_gap);
        let act = HitAction::IconHoverEffectChip(eff);
        let selected = bounce_en && view.config.icon_hover_effect == eff;
        cv.draw_pill(
            ex,
            128,
            eff_w,
            28,
            eff.display_name(),
            selected,
            bounce_en && view.hovered == Some(act),
            None,
            t,
        );
        push_hit(hits, scale, ex, 128, eff_w, 28, act, bounce_en);
    }

    // Row 3: 动效幅度滑块
    let bh = view.config.icon_bounce_height.clamp(3, 16);
    cv.text(
        222,
        166,
        140,
        20,
        "动效幅度",
        if bounce_en {
            t.text_secondary
        } else {
            t.text_muted
        },
        FontKind::Body,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        540,
        166,
        138,
        20,
        format!("{bh} px"),
        if bounce_en { t.accent } else { t.text_muted },
        FontKind::Mono,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_slider(
        222,
        188,
        456,
        3,
        16,
        bh,
        view.hovered == Some(HitAction::Slider(SliderId::BounceHeight)),
        view.dragging_slider == Some(SliderId::BounceHeight),
        bounce_en,
        t,
    );
    push_slider_hit(
        hits,
        scale,
        222,
        186,
        456,
        26,
        SliderId::BounceHeight,
        bounce_en,
    );

    cv.fill_rect(222, 222, 456, 1, t.divider);

    // Row 4: 动态场景切换
    cv.text(
        222,
        231,
        340,
        20,
        "启用动态场景自动切换",
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        222,
        251,
        370,
        16,
        "根据最大化窗口、全屏应用、开始菜单与省电状态自动切换外观",
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_toggle(
        636,
        239,
        view.config.dynamic_rules_enabled,
        view.hovered == Some(HitAction::DynamicEnableToggle),
        true,
        t,
    );
    push_hit(
        hits,
        scale,
        632,
        235,
        50,
        30,
        HitAction::DynamicEnableToggle,
        true,
    );

    cv.fill_rect(222, 275, 456, 1, t.divider);

    // Row 5: 开机自启
    cv.text(
        222,
        284,
        340,
        20,
        "随 Windows 开机自动启动",
        t.text_primary,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.text(
        222,
        304,
        370,
        16,
        "静默驻留右下角托盘，不修改任何系统外观项，退出即无损还原",
        t.text_muted,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    cv.draw_toggle(
        636,
        292,
        view.autostart_on,
        view.hovered == Some(HitAction::AutostartToggle),
        true,
        t,
    );
    push_hit(
        hits,
        scale,
        632,
        288,
        50,
        30,
        HitAction::AutostartToggle,
        true,
    );

    // 卡片 2：运行诊断与冲突维护
    cv.draw_card(204, 344, 492, 134, t);
    let has_conflict = view.conflict_exe.is_some();

    let (banner_bg, banner_border, banner_fg, dot_c) = if has_conflict {
        (t.warn_bg, t.warn_border, t.warn_fg, t.warn_dot)
    } else {
        (t.success_bg, t.card_border, t.success_fg, t.success_dot)
    };
    cv.fill_rrect(222, 358, 456, 56, 8.0, banner_bg);
    cv.stroke_rrect(222, 358, 456, 56, 8.0, 1.0, banner_border);
    cv.fill_circle(240.0, 376.0, 4.0, dot_c);

    let title_str = if let Some(exe) = view.conflict_exe {
        format!("检测到同类任务栏冲突软件：{exe}")
    } else if !view.is_win11 {
        format!("Win10 ({}) · WCA 任务栏引擎运行正常", view.win_build)
    } else if view.tap_connected {
        format!("Win11 ({}) · XAML TAP 引擎已稳定挂载", view.win_build)
    } else if view.tap_last_hr != 0 {
        format!("Win11 ({}) · TAP 未连接 (0x{:08X})", view.win_build, view.tap_last_hr)
    } else {
        format!("Win11 ({}) · 正在等待 XAML TAP 挂载...", view.win_build)
    };
    let sub_str = if has_conflict {
        "同类任务栏软件会抢占磨砂与透明效果，建议点击下方按钮一键清理并重新接管。".to_string()
    } else if view.is_win11 {
        format!(
            "任务栏背景追踪: {}   |   悬停图标追踪: {}   |   已挂载系统面板宿主: {}",
            view.tap_bg_count, view.tap_icon_count, view.tap_hosts
        )
    } else {
        "当前为 Windows 10 环境，支持全部任务栏透明样式与动态场景规则。".to_string()
    };

    cv.text(
        252,
        365,
        412,
        20,
        title_str,
        banner_fg,
        FontKind::BodyBold,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    cv.text(
        236,
        388,
        428,
        18,
        sub_str,
        t.text_secondary,
        FontKind::Small,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );

    // 快捷维护按钮行
    cv.draw_button(
        222,
        428,
        152,
        32,
        "一键检测并清理冲突",
        if has_conflict {
            BtnVariant::Warning
        } else {
            BtnVariant::Primary
        },
        view.hovered == Some(HitAction::CleanConflict),
        true,
        t,
    );
    push_hit(hits, scale, 222, 428, 152, 32, HitAction::CleanConflict, true);

    cv.draw_button(
        384,
        428,
        146,
        32,
        "重新挂载 XAML TAP",
        BtnVariant::Secondary,
        view.hovered == Some(HitAction::ReconnectTap),
        view.is_win11,
        t,
    );
    push_hit(
        hits,
        scale,
        384,
        428,
        146,
        32,
        HitAction::ReconnectTap,
        view.is_win11,
    );

    cv.draw_button(
        540,
        428,
        138,
        32,
        "恢复全部默认配置",
        BtnVariant::Secondary,
        view.hovered == Some(HitAction::ResetDefault),
        true,
        t,
    );
    push_hit(hits, scale, 540, 428, 138, 32, HitAction::ResetDefault, true);
}
