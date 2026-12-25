use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 任务栏外观样式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskbarStyle {
    /// 系统原色（不做透明干预，还原系统默认样式）
    Normal,
    /// 完全透明
    Clear,
    /// 毛玻璃模糊 (BlurBehind)
    Blur,
    /// 亚克力磨砂 (Win11 原生 XAML AcrylicBrush / Win10 WCA Acrylic)
    Acrylic,
    /// 纯色填充 (Win11 原生 XAML SolidColorBrush / Win10 WCA Gradient)
    Opaque,
}

impl TaskbarStyle {
    pub const ALL: [TaskbarStyle; 5] = [
        TaskbarStyle::Normal,
        TaskbarStyle::Clear,
        TaskbarStyle::Blur,
        TaskbarStyle::Acrylic,
        TaskbarStyle::Opaque,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            TaskbarStyle::Normal => "系统原色",
            TaskbarStyle::Clear => "完全透明",
            TaskbarStyle::Blur => "毛玻璃模糊",
            TaskbarStyle::Acrylic => "亚克力磨砂",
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
    /// 鼠标悬停任务栏图标时是否触发弹跳动画（Win11）
    pub icon_bounce_enabled: bool,
    /// 图标弹跳高度（逻辑像素，3..=16）
    pub icon_bounce_height: i32,
    /// 溢出托盘（隐藏图标弹出栏）模糊化
    pub flyout_overflow_enabled: bool,
    /// 开始菜单模糊化
    pub flyout_start_menu_enabled: bool,
    /// 快捷控制中心模糊化
    pub flyout_control_center_enabled: bool,
    /// 通知中心与日历面板模糊化
    pub flyout_notifications_enabled: bool,
    /// 键盘布局（输入法切换）面板模糊化
    pub flyout_input_switcher_enabled: bool,
    /// 系统弹出面板底色浓度（0..=220，越低越通透，默认 45 约 18%）
    pub flyout_tint_opacity: u8,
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
            icon_bounce_height: 8,
            flyout_overflow_enabled: true,
            flyout_start_menu_enabled: true,
            flyout_control_center_enabled: true,
            flyout_notifications_enabled: true,
            flyout_input_switcher_enabled: true,
            flyout_tint_opacity: 45,
            poll_interval_ms: 150,
        }
    }
}

impl AppConfig {
    pub fn flyout_mask(&self) -> u32 {
        let mut mask = 0u32;
        if self.flyout_overflow_enabled {
            mask |= crate::ipc::FLYOUT_FLAG_OVERFLOW;
        }
        if self.flyout_start_menu_enabled {
            mask |= crate::ipc::FLYOUT_FLAG_START_MENU;
        }
        if self.flyout_control_center_enabled {
            mask |= crate::ipc::FLYOUT_FLAG_CONTROL_CENTER;
        }
        if self.flyout_notifications_enabled {
            mask |= crate::ipc::FLYOUT_FLAG_NOTIFICATIONS;
        }
        if self.flyout_input_switcher_enabled {
            mask |= crate::ipc::FLYOUT_FLAG_INPUT_SWITCHER;
        }
        mask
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

    pub fn load_or_default(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default()
            }
            Err(_) => Self::default(),
        }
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
