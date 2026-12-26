# FrostShell（霜壳）

轻量级纯 Rust 编写的 **Windows 11 / 10 任务栏与系统弹出面板毛玻璃美化工具**。  
单文件便携运行（< 800 KB，内存占用 ~15 MB），无需管理员权限，**不永久修改任何系统设置**，退出程序自动无损还原原貌。

---

## 核心特性

### 1. 任务栏透明与动态场景美化
- 支持 6 种外观样式：**系统原色**、**完全透明**、**毛玻璃模糊**、**亚克力磨砂**、**液态玻璃（Liquid Glass）**、**纯色填充**（任意 RGB 颜色 + 0~255 不透明度实时预览）
- 支持 Win11 任务栏顶部边框细线开关
- 支持动态场景自动切换：**桌面常规**、**窗口最大化**、**全屏应用/游戏**、**开始菜单**、**搜索面板**、**省电模式**
- 完美兼容 Windows 11 24H2 / 26H2，按下开始键不闪烁、不意外变透明

### 2. Win11 五大系统面板独立定制（样式 / 颜色 / 不透明度 / 模糊强度）
基于纯 Rust 实现的 COM 聚合 `XamlCompositionBrushBase`（`Compositor::CreateBackdropBrush` + Direct2D `GaussianBlurEffect` + `FloodEffect` + `CompositeEffect`），提供真正的 GPU 硬件高斯毛玻璃，失焦不降级发黑：
- **溢出托盘（隐藏图标弹出栏）**
- **开始菜单**
- **快捷控制中心**
- **通知中心与日历**（严格按前台唤醒挂载，绝不触发 PLM 挂起冻结）
- **键盘布局（输入法切换面板）**（动态端点闭环检测 + 遮罩清空）

全部 5 处面板均支持与任务栏一致的**完全独立定制**：各自开关、6 种材质样式（系统原色 / 完全透明 / 毛玻璃模糊 / 亚克力磨砂 / 液态玻璃 / 纯色填充）、自定义 RGB 混合颜色、0~255 不透明度以及 `4~40 px` 模糊强度，并支持一键「同步到全部面板」。

### 3. 多种任务栏图标悬停交互动效
- 基于 `Windows.UI.Composition` GPU 硬件加速关键帧动画
- 支持 4 种动效风格自由切换：**弹性跳动**、**果冻缩放（macOS Dock 风格）**、**轻盈上浮**、**趣味摇摆**，幅度 `3~16 px` 可调

### 4. 安全与零残留
- 纯用户态运行，不修改系统文件或注册表外观项（仅当主动勾选「开机自动启动」时写入 `HKCU\...\Run\FrostShell`）
- 退出软件或进程异常终止时，自动还原任务栏及全部 5 处系统面板的原始画刷与不透明度
- 内置 **冲突检测与一键清理**（自动识别 TranslucentTB / TaskbarX / RoundedTB / SmartTaskbar / MicaForEveryone / Windhawk 等同类任务栏抢占软件，支持一键结束冲突并重新接管）

---

## 使用方法

1. 从 [Releases](https://github.com/p0u0m0a/FrostShell/releases) 下载 `FrostShell-v1.4.0-Win11-x64.zip` 解压，或直接双击 `FrostShell.exe`。
2. 首次运行时会自动将运行时模块释放至 `C:\ProgramData\FrostShell\` 并自动配置 AppContainer / LPAC 权限，从桌面、下载目录或任意位置启动均可生效（注：五大系统面板模糊化与图标悬停弹跳仅支持 **Windows 11**；Windows 10 仅支持任务栏美化）。
3. 程序常驻右下角系统托盘：
   - **左键单击托盘图标**：打开设置窗口
   - **右键单击托盘图标**：快捷切换样式、单独开关五大面板、退出并还原任务栏
4. 支持静默启动参数：`FrostShell.exe --silent`

---

## 项目架构

```text
FrostShell/
├── frost-shared/   # 配置模型（frostshell.json）与跨进程 IPC（共享内存 + 跨 AppContainer 快照）
├── frost-tap/      # Win11 XAML Diagnostics TAP 动态库（纯 Rust XamlBlurBrush + 视觉树追踪 + 图标弹跳）
├── frost-shell/    # 原生 Win32 高 DPI 设置界面、系统托盘、事件钩子、WCA 渲染与自释放宿主
└── package.ps1     # 一键编译、内嵌高清图标/清单并打包便携版脚本
```

---

## 从源码构建

### 环境要求
- Windows 10 / 11 (x64)
- Rust 工具链 (`stable-x86_64-pc-windows-gnu` 或 `msvc`)

### 手动编译
注意：`frost-shell` 编译时会内嵌 `frostshell_tap.dll`，因此需先编译 `frost-tap`：

```powershell
cargo build --release -p frost-tap
cargo build --release -p frost-shell
```

### 一键编译并打包（自动嵌入图标、清单并生成 ZIP）
```powershell
powershell -ExecutionPolicy Bypass -File .\package.ps1
```

---

## 致谢与许可

- 部分 Win11 XAML 视觉树节点与 `XamlBlurBrush` 思路参考自开源社区（Windhawk / TranslucentTB）。
- 本项目基于 [MIT License](LICENSE) 开源。
