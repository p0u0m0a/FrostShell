use crate::ipc::{
    FlyoutPanelSpec, FLYOUT_COUNT, FLYOUT_FLAG_CONTROL_CENTER, FLYOUT_FLAG_INPUT_SWITCHER,
    FLYOUT_FLAG_NOTIFICATIONS, FLYOUT_FLAG_OVERFLOW, FLYOUT_FLAG_START_MENU,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 任务栏与系统面板外观样式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskbarStyle {
    /// 系统原色（不做透明干预，还原系统默认样式）
    Normal,
    /// 完全透明
    Clear,
    /// 毛玻璃模糊 (BlurBehind / GPU GaussianBlur)
    Blur,
    /// 亚克力磨砂 (带颜色与不透明度的磨砂玻璃)
    Acrylic,
    /// 液态玻璃 (高饱和折射模糊 + 镜面高光反射 + 晶透边框)
    LiquidGlass,
    /// 纯色填充 (精确 ARGB 纯色或半透明纯色)
    Opaque,
}

impl TaskbarStyle {
    pub const ALL: [TaskbarStyle; 6] = [
        TaskbarStyle::Normal,
        TaskbarStyle::Clear,
        TaskbarStyle::Blur,
        TaskbarStyle::Acrylic,
        TaskbarStyle::LiquidGlass,
        TaskbarStyle::Opaque,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            TaskbarStyle::Normal => "系统原色",
            TaskbarStyle::Clear => "完全透明",
            TaskbarStyle::Blur => "毛玻璃模糊",
            TaskbarStyle::Acrylic => "亚克力磨砂",
            TaskbarStyle::LiquidGlass => "液态玻璃",
            TaskbarStyle::Opaque => "纯色填充",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(TaskbarStyle::Clear)
    }

    pub fn to_index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(1)
    }
}

/// 任务栏图标悬停动效类型（Win11 GPU 硬件加速）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IconHoverEffect {
    /// 经典弹性跳动
    #[default]
    Bounce,
    /// macOS Dock 风格果冻放大缩放
    DockZoom,
    /// 轻盈上浮微放
    FloatLift,
    /// 趣味钟摆微摇
    Wiggle,
}

impl IconHoverEffect {
    pub const ALL: [IconHoverEffect; 4] = [
        IconHoverEffect::Bounce,
        IconHoverEffect::DockZoom,
        IconHoverEffect::FloatLift,
        IconHoverEffect::Wiggle,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            IconHoverEffect::Bounce => "弹性跳动",
            IconHoverEffect::DockZoom => "果冻缩放",
            IconHoverEffect::FloatLift => "轻盈上浮",
            IconHoverEffect::Wiggle => "趣味摇摆",
        }
    }

    pub fn to_wire_code(self) -> u32 {
        match self {
            IconHoverEffect::Bounce => 0,
            IconHoverEffect::DockZoom => 1,
            IconHoverEffect::FloatLift => 2,
            IconHoverEffect::Wiggle => 3,
        }
    }
}

/// 单个场景的任务栏外观配置
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    pub style: TaskbarStyle,
    /// ARGB 颜色值 (0xAARRGGBB)
    pub color: u32,
    /// 是否显示 Win11 任务栏顶部细线 (BackgroundStroke)
    pub show_line: bool,
}

impl Appearance {
    pub fn clear() -> Self {
        Self {
            style: TaskbarStyle::Clear,
            color: 0x00_00_00_00,
            show_line: false,
        }
    }

    pub fn acrylic_dark() -> Self {
        Self {
            style: TaskbarStyle::Acrylic,
            color: 0x8C_18_18_1C,
            show_line: false,
        }
    }

    pub fn blur_dark() -> Self {
        Self {
            style: TaskbarStyle::Blur,
            color: 0x60_10_10_14,
            show_line: false,
        }
    }

    pub fn normal() -> Self {
        Self {
            style: TaskbarStyle::Normal,
            color: 0xFF_00_00_00,
            show_line: true,
        }
    }

    pub fn alpha(self) -> u8 {
        ((self.color >> 24) & 0xFF) as u8
    }

    pub fn red(self) -> u8 {
        ((self.color >> 16) & 0xFF) as u8
    }

    pub fn green(self) -> u8 {
        ((self.color >> 8) & 0xFF) as u8
    }

    pub fn blue(self) -> u8 {
        (self.color & 0xFF) as u8
    }

    /// 转换为 SetWindowCompositionAttribute 所需的 0xAABBGGRR 格式
    pub fn to_abgr(self) -> u32 {
        let a = self.alpha() as u32;
        let r = self.red() as u32;
        let g = self.green() as u32;
        let b = self.blue() as u32;
        (a << 24) | (b << 16) | (g << 8) | r
    }

    /// 转换为 Win32 COLORREF (0x00BBGGRR)
    pub fn to_colorref(self) -> u32 {
        let r = self.red() as u32;
        let g = self.green() as u32;
        let b = self.blue() as u32;
        (b << 16) | (g << 8) | r
    }

    pub fn set_rgb_from_colorref(&mut self, colorref: u32) {
        let r = colorref & 0xFF;
        let g = (colorref >> 8) & 0xFF;
        let b = (colorref >> 16) & 0xFF;
        let a = (self.color >> 24) & 0xFF;
        self.color = (a << 24) | (r << 16) | (g << 8) | b;
    }

    pub fn set_alpha(&mut self, alpha: u8) {
        self.color = ((alpha as u32) << 24) | (self.color & 0x00FF_FFFF);
    }
}

/// 可开关的动态规则外观
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleAppearance {
    pub enabled: bool,
    pub appearance: Appearance,
}

/// 场景索引（供设置界面与规则切换使用）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    Desktop,
    Maximized,
    Fullscreen,
    StartMenu,
    SearchMenu,
    BatterySaver,
}

impl SceneKind {
    pub const ALL: [SceneKind; 6] = [
        SceneKind::Desktop,
        SceneKind::Maximized,
        SceneKind::Fullscreen,
        SceneKind::StartMenu,
        SceneKind::SearchMenu,
        SceneKind::BatterySaver,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            SceneKind::Desktop => "桌面常规（默认）",
            SceneKind::Maximized => "窗口最大化时",
            SceneKind::Fullscreen => "全屏应用 / 游戏时",
            SceneKind::StartMenu => "打开开始菜单时",
            SceneKind::SearchMenu => "打开搜索面板时",
            SceneKind::BatterySaver => "省电模式开启时",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(SceneKind::Desktop)
    }
}

/// 5 大 Win11 系统弹出面板枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlyoutKind {
    Overflow = 0,
    StartMenu = 1,
    ControlCenter = 2,
    Notifications = 3,
    InputSwitcher = 4,
}

impl FlyoutKind {
    pub const ALL: [FlyoutKind; FLYOUT_COUNT] = [
        FlyoutKind::Overflow,
        FlyoutKind::StartMenu,
        FlyoutKind::ControlCenter,
        FlyoutKind::Notifications,
        FlyoutKind::InputSwitcher,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            FlyoutKind::Overflow => "溢出托盘（隐藏图标）",
            FlyoutKind::StartMenu => "开始菜单",
            FlyoutKind::ControlCenter => "快捷控制中心",
            FlyoutKind::Notifications => "通知中心与日历",
            FlyoutKind::InputSwitcher => "键盘布局（输入法切换）",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(FlyoutKind::Overflow)
    }

    pub fn to_index(self) -> usize {
        self as usize
    }

    pub fn flag_bit(self) -> u32 {
        match self {
            FlyoutKind::Overflow => FLYOUT_FLAG_OVERFLOW,
            FlyoutKind::StartMenu => FLYOUT_FLAG_START_MENU,
            FlyoutKind::ControlCenter => FLYOUT_FLAG_CONTROL_CENTER,
            FlyoutKind::Notifications => FLYOUT_FLAG_NOTIFICATIONS,
            FlyoutKind::InputSwitcher => FLYOUT_FLAG_INPUT_SWITCHER,
        }
    }
}

/// 单个系统面板的独立外观配置（与任务栏外观配置保持一致的体验）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlyoutRule {
    pub enabled: bool,
    pub style: TaskbarStyle,
    /// ARGB 颜色值 (0xAARRGGBB)
    pub color: u32,
    /// 高斯模糊强度（4..=40，默认 20；作用于毛玻璃模糊与亚克力磨砂）
    pub blur_radius: u8,
}

impl Default for FlyoutRule {
    fn default() -> Self {
        Self {
            enabled: true,
            style: TaskbarStyle::Acrylic,
            color: 0x2D_E6_E6_E6,
            blur_radius: 20,
        }
    }
}

impl FlyoutRule {
    pub fn default_for_theme(light_theme: bool) -> Self {
        Self {
            enabled: true,
            style: TaskbarStyle::Acrylic,
            color: if light_theme {
                0x2D_E6_E6_E6
            } else {
                0x36_28_28_28
            },
            blur_radius: 20,
        }
    }

    pub fn is_active(self) -> bool {
        self.enabled && self.style != TaskbarStyle::Normal
    }

    pub fn alpha(self) -> u8 {
        ((self.color >> 24) & 0xFF) as u8
    }

    pub fn red(self) -> u8 {
        ((self.color >> 16) & 0xFF) as u8
    }

    pub fn green(self) -> u8 {
        ((self.color >> 8) & 0xFF) as u8
    }

    pub fn blue(self) -> u8 {
        (self.color & 0xFF) as u8
    }

    pub fn to_colorref(self) -> u32 {
        let r = self.red() as u32;
        let g = self.green() as u32;
        let b = self.blue() as u32;
        (b << 16) | (g << 8) | r
    }

    pub fn set_rgb_from_colorref(&mut self, colorref: u32) {
        let r = colorref & 0xFF;
        let g = (colorref >> 8) & 0xFF;
        let b = (colorref >> 16) & 0xFF;
        let a = (self.color >> 24) & 0xFF;
        self.color = (a << 24) | (r << 16) | (g << 8) | b;
    }

    pub fn set_alpha(&mut self, alpha: u8) {
        self.color = ((alpha as u32) << 24) | (self.color & 0x00FF_FFFF);
    }

    pub fn to_wire_spec(self, light_theme: bool) -> FlyoutPanelSpec {
        let effective_argb = match self.style {
            TaskbarStyle::Blur => {
                // 毛玻璃模糊无需手动选色，使用极低透明度的中性底色保持通透质感
                if light_theme {
                    0x0C_F3_F3_F3
                } else {
                    0x0C_18_18_1C
                }
            }
            TaskbarStyle::Clear => 0x00_00_00_00,
            _ => self.color,
        };
        FlyoutPanelSpec::pack(self.enabled, self.style, effective_argb, self.blur_radius)
    }
}

/// 5 大系统面板的独立配置集合
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlyoutConfigs {
    pub overflow: FlyoutRule,
    pub start_menu: FlyoutRule,
    pub control_center: FlyoutRule,
    pub notifications: FlyoutRule,
    pub input_switcher: FlyoutRule,
}

impl Default for FlyoutConfigs {
    fn default() -> Self {
        let rule = FlyoutRule::default();
        Self {
            overflow: rule,
            start_menu: rule,
            control_center: rule,
            notifications: rule,
            input_switcher: rule,
        }
    }
}

impl FlyoutConfigs {
    pub fn default_for_theme(light_theme: bool) -> Self {
        let rule = FlyoutRule::default_for_theme(light_theme);
        Self {
            overflow: rule,
            start_menu: rule,
            control_center: rule,
            notifications: rule,
            input_switcher: rule,
        }
    }

    pub fn get(&self, kind: FlyoutKind) -> FlyoutRule {
        match kind {
            FlyoutKind::Overflow => self.overflow,
            FlyoutKind::StartMenu => self.start_menu,
            FlyoutKind::ControlCenter => self.control_center,
            FlyoutKind::Notifications => self.notifications,
            FlyoutKind::InputSwitcher => self.input_switcher,
        }
    }

    pub fn get_mut(&mut self, kind: FlyoutKind) -> &mut FlyoutRule {
        match kind {
            FlyoutKind::Overflow => &mut self.overflow,
            FlyoutKind::StartMenu => &mut self.start_menu,
            FlyoutKind::ControlCenter => &mut self.control_center,
            FlyoutKind::Notifications => &mut self.notifications,
            FlyoutKind::InputSwitcher => &mut self.input_switcher,
        }
    }

    pub fn apply_style_to_all(&mut self, template: FlyoutRule) {
        for kind in FlyoutKind::ALL {
            let slot = self.get_mut(kind);
            slot.style = template.style;
            slot.color = template.color;
            slot.blur_radius = template.blur_radius;
        }
    }

    pub fn mask(&self) -> u32 {
        let mut m = 0u32;
        for kind in FlyoutKind::ALL {
            if self.get(kind).is_active() {
                m |= kind.flag_bit();
            }
        }
        m
    }

    pub fn to_wire_specs(&self, light_theme: bool) -> [FlyoutPanelSpec; FLYOUT_COUNT] {
        [
            self.overflow.to_wire_spec(light_theme),
            self.start_menu.to_wire_spec(light_theme),
            self.control_center.to_wire_spec(light_theme),
            self.notifications.to_wire_spec(light_theme),
            self.input_switcher.to_wire_spec(light_theme),
        ]
    }
}

/// 全局应用配置
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// 动态规则总开关
    pub dynamic_rules_enabled: bool,
    /// 默认桌面状态外观
    pub desktop: Appearance,
    /// 窗口最大化时
    pub maximized: RuleAppearance,
    /// 全屏应用/游戏时
    pub fullscreen: RuleAppearance,
    /// 打开开始菜单时
    pub start_menu: RuleAppearance,
    /// 打开搜索菜单时
    pub search_menu: RuleAppearance,
    /// 省电模式时
    pub battery_saver: RuleAppearance,
    /// 鼠标悬停任务栏图标时是否触发交互动效（Win11）
    pub icon_bounce_enabled: bool,
    /// 图标悬停动效类型（弹性跳动 / 果冻缩放 / 轻盈上浮 / 趣味摇摆）
    pub icon_hover_effect: IconHoverEffect,
    /// 图标悬停动效幅度（逻辑像素，3..=16）
    pub icon_bounce_height: i32,
    /// 5 处系统面板的独立外观定制规则
    pub flyouts: FlyoutConfigs,
    /// 状态轮询保底间隔（毫秒，配合事件钩子使用）
    pub poll_interval_ms: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dynamic_rules_enabled: true,
            desktop: Appearance::clear(),
            maximized: RuleAppearance {
                enabled: false,
                appearance: Appearance::acrylic_dark(),
            },
            fullscreen: RuleAppearance {
                enabled: true,
                appearance: Appearance::normal(),
            },
            start_menu: RuleAppearance {
                enabled: false,
                appearance: Appearance::acrylic_dark(),
            },
            search_menu: RuleAppearance {
                enabled: false,
                appearance: Appearance::acrylic_dark(),
            },
            battery_saver: RuleAppearance {
                enabled: false,
                appearance: Appearance::normal(),
            },
            icon_bounce_enabled: true,
            icon_hover_effect: IconHoverEffect::Bounce,
            icon_bounce_height: 8,
            flyouts: FlyoutConfigs::default(),
            poll_interval_ms: 150,
        }
    }
}

impl AppConfig {
    pub fn flyout_mask(&self) -> u32 {
        self.flyouts.mask()
    }

    pub fn config_path() -> PathBuf {
        // 如果直接从压缩包临时目录运行，将配置保存在 C:\ProgramData\FrostShell\ 防止重启丢失
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let dir_lower = dir.to_string_lossy().to_ascii_lowercase();
                if !dir_lower.contains("\\appdata\\local\\temp\\") {
                    return dir.join("frostshell.json");
                }
            }
        }
        let pd = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
            .join("FrostShell");
        let _ = std::fs::create_dir_all(&pd);
        pd.join("frostshell.json")
    }

    /// 读取配置文件，自动兼容并无缝迁移 v1.0/v1.1 旧版扁平 flyout_* 字段
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let cleaned = text.trim_start_matches('\u{feff}');
        let Ok(raw_val) = serde_json::from_str::<serde_json::Value>(cleaned) else {
            return Self::default();
        };
        let mut cfg: AppConfig = serde_json::from_value(raw_val.clone()).unwrap_or_default();

        // 若旧版配置文件中尚无 "flyouts" 对象，则从旧字段无损迁移
        if raw_val.get("flyouts").is_none() {
            if let Some(obj) = raw_val.as_object() {
                let legacy_opacity = obj
                    .get("flyout_tint_opacity")
                    .and_then(|v| v.as_u64())
                    .map(|v| v.min(255) as u8)
                    .unwrap_or(45);
                let mut base = FlyoutRule::default();
                base.set_alpha(legacy_opacity);

                let map_bool = |key: &str| {
                    obj.get(key).and_then(|v| v.as_bool()).unwrap_or(true)
                };
                cfg.flyouts.overflow = FlyoutRule {
                    enabled: map_bool("flyout_overflow_enabled"),
                    ..base
                };
                cfg.flyouts.start_menu = FlyoutRule {
                    enabled: map_bool("flyout_start_menu_enabled"),
                    ..base
                };
                cfg.flyouts.control_center = FlyoutRule {
                    enabled: map_bool("flyout_control_center_enabled"),
                    ..base
                };
                cfg.flyouts.notifications = FlyoutRule {
                    enabled: map_bool("flyout_notifications_enabled"),
                    ..base
                };
                cfg.flyouts.input_switcher = FlyoutRule {
                    enabled: map_bool("flyout_input_switcher_enabled"),
                    ..base
                };
            }
        }

        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    pub fn scene_appearance(&self, scene: SceneKind) -> (bool, Appearance) {
        match scene {
            SceneKind::Desktop => (true, self.desktop),
            SceneKind::Maximized => (self.maximized.enabled, self.maximized.appearance),
            SceneKind::Fullscreen => (self.fullscreen.enabled, self.fullscreen.appearance),
            SceneKind::StartMenu => (self.start_menu.enabled, self.start_menu.appearance),
            SceneKind::SearchMenu => (self.search_menu.enabled, self.search_menu.appearance),
            SceneKind::BatterySaver => (self.battery_saver.enabled, self.battery_saver.appearance),
        }
    }

    pub fn set_scene_appearance(&mut self, scene: SceneKind, enabled: bool, appearance: Appearance) {
        match scene {
            SceneKind::Desktop => self.desktop = appearance,
            SceneKind::Maximized => {
                self.maximized.enabled = enabled;
                self.maximized.appearance = appearance;
            }
            SceneKind::Fullscreen => {
                self.fullscreen.enabled = enabled;
                self.fullscreen.appearance = appearance;
            }
            SceneKind::StartMenu => {
                self.start_menu.enabled = enabled;
                self.start_menu.appearance = appearance;
            }
            SceneKind::SearchMenu => {
                self.search_menu.enabled = enabled;
                self.search_menu.appearance = appearance;
            }
            SceneKind::BatterySaver => {
                self.battery_saver.enabled = enabled;
                self.battery_saver.appearance = appearance;
            }
        }
    }
}
