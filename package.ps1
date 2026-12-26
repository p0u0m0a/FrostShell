$ErrorActionPreference = 'Stop'

# 若存在 D:\Rust 工具链则自动优先加入环境；其他环境直接使用系统默认 Cargo
if (Test-Path 'D:\Rust\.cargo\bin') {
    $env:RUSTUP_HOME = 'D:\Rust\.rustup'
    $env:CARGO_HOME  = 'D:\Rust\.cargo'
    $env:PATH        = "D:\Rust\.cargo\bin;$env:PATH"
    if (-not $env:CARGO_TARGET_DIR) {
        $env:CARGO_TARGET_DIR = 'D:\Rust\target-frostshell'
    }
}

$repoRoot   = $PSScriptRoot
$targetBase = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot 'target' }
$targetRel  = Join-Path $targetBase 'release'
$releaseDir = Join-Path $repoRoot 'release'
$zipPath    = Join-Path $releaseDir 'FrostShell-v1.0.2-Win11-x64.zip'

Set-Location $repoRoot

Write-Host '[1/4] Building frost-tap (frostshell_tap.dll)...'
cargo build --release -p frost-tap
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '[2/4] Building frost-shell (FrostShell.exe with embedded TAP DLL)...'
cargo build --release -p frost-shell
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '[3/4] Embedding HD multi-size glass icon + Win11 DPI/Controls manifest into FrostShell.exe...'
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

public static class FrostPeEmbedder {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr BeginUpdateResourceW(string pFileName, bool bDeleteExistingResources);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateResourceW(IntPtr hUpdate, IntPtr lpType, IntPtr lpName, ushort wLanguage, byte[] lpData, uint cbData);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EndUpdateResourceW(IntPtr hUpdate, bool fDiscard);

    static float Lerp(float a, float b, float t) { return a + (b - a) * t; }

    static float SdRoundedBox(float px, float py, float bx, float by, float r) {
        float qx = Math.Abs(px) - bx + r;
        float qy = Math.Abs(py) - by + r;
        float ox = Math.Max(qx, 0f);
        float oy = Math.Max(qy, 0f);
        float outside = (float)Math.Sqrt(ox * ox + oy * oy);
        float inside = Math.Min(Math.Max(qx, qy), 0f);
        return outside + inside - r;
    }

    static byte[] RenderIconPng(int size) {
        using (var bmp = new Bitmap(size, size, PixelFormat.Format32bppArgb)) {
            float s = size / 32.0f;
            for (int y = 0; y < size; y++) {
                for (int x = 0; x < size; x++) {
                    float fx = (x + 0.5f) / s;
                    float fy = (y + 0.5f) / s;

                    float dist = SdRoundedBox(fx - 16f, fy - 16f, 14f, 14f, 7f);
                    float cov = Math.Max(0f, Math.Min(1f, (0.5f - dist) * s * 0.7f));
                    if (cov <= 0.001f) {
                        bmp.SetPixel(x, y, Color.FromArgb(0, 0, 0, 0));
                        continue;
                    }

                    float t = Math.Max(0f, Math.Min(1f, (fx + fy) / 64f));
                    float r = Lerp(38f, 16f, t);
                    float g = Lerp(132f, 206f, t);
                    float b = Lerp(246f, 232f, t);
                    float a = 248f * cov;

                    if (fy < 19.5f && dist < -1.5f) {
                        float glass = Math.Max(0f, Math.Min(1f, (19.5f - fy) / 18f)) * 0.25f;
                        r = Lerp(r, 255f, glass);
                        g = Lerp(g, 255f, glass);
                        b = Lerp(b, 255f, glass);
                    }

                    float barDist = SdRoundedBox(fx - 16f, fy - 23.5f, 10.5f, 3.2f, 2.2f);
                    if (barDist < 0.6f) {
                        float barCov = Math.Max(0f, Math.Min(1f, (0.5f - barDist) * s * 0.7f));
                        r = Lerp(r, 245f, barCov * 0.90f);
                        g = Lerp(g, 250f, barCov * 0.92f);
                        b = Lerp(b, 255f, barCov * 0.96f);
                        a = Math.Max(a, 255f * barCov);
                    }

                    float[] dots = { 11.5f, 16.0f, 20.5f };
                    foreach (float cx in dots) {
                        float dx = fx - cx, dy = fy - 23.5f;
                        float d = (float)Math.Sqrt(dx * dx + dy * dy) - 1.35f;
                        if (d < 0.6f) {
                            float dotCov = Math.Max(0f, Math.Min(1f, (0.5f - d) * s * 0.7f));
                            r = Lerp(r, 22f, dotCov);
                            g = Lerp(g, 92f, dotCov);
                            b = Lerp(b, 210f, dotCov);
                        }
                    }

                    if (dist > -1.6f && dist < 0f) {
                        r = Lerp(r, 255f, 0.30f);
                        g = Lerp(g, 255f, 0.30f);
                        b = Lerp(b, 255f, 0.30f);
                    }

                    int au = Math.Max(0, Math.Min(255, (int)Math.Round(a)));
                    int ru = Math.Max(0, Math.Min(255, (int)Math.Round(r)));
                    int gu = Math.Max(0, Math.Min(255, (int)Math.Round(g)));
                    int bu = Math.Max(0, Math.Min(255, (int)Math.Round(b)));
                    bmp.SetPixel(x, y, Color.FromArgb(au, ru, gu, bu));
                }
            }
            using (var ms = new MemoryStream()) {
                bmp.Save(ms, ImageFormat.Png);
                return ms.ToArray();
            }
        }
    }

    public static void EmbedAll(string exePath, string manifestPath) {
        byte[] manifestBytes = File.ReadAllBytes(manifestPath);
        int[] sizes = { 32, 48, 256 };
        byte[][] pngs = new byte[sizes.Length][];
        for (int i = 0; i < sizes.Length; i++) {
            pngs[i] = RenderIconPng(sizes[i]);
        }

        using (var ms = new MemoryStream())
        using (var bw = new BinaryWriter(ms)) {
            bw.Write((ushort)0);
            bw.Write((ushort)1);
            bw.Write((ushort)sizes.Length);
            for (int i = 0; i < sizes.Length; i++) {
                byte dim = (sizes[i] >= 256) ? (byte)0 : (byte)sizes[i];
                bw.Write(dim);
                bw.Write(dim);
                bw.Write((byte)0);
                bw.Write((byte)0);
                bw.Write((ushort)1);
                bw.Write((ushort)32);
                bw.Write((uint)pngs[i].Length);
                bw.Write((ushort)(i + 1));
            }
            byte[] grpBytes = ms.ToArray();

            IntPtr h = BeginUpdateResourceW(exePath, false);
            if (h == IntPtr.Zero) throw new Exception("BeginUpdateResourceW failed: " + Marshal.GetLastWin32Error());
            try {
                for (int i = 0; i < pngs.Length; i++) {
                    if (!UpdateResourceW(h, (IntPtr)3, (IntPtr)(i + 1), 0x0409, pngs[i], (uint)pngs[i].Length))
                        throw new Exception("UpdateResourceW RT_ICON failed: " + Marshal.GetLastWin32Error());
                }
                if (!UpdateResourceW(h, (IntPtr)14, (IntPtr)1, 0x0409, grpBytes, (uint)grpBytes.Length))
                    throw new Exception("UpdateResourceW RT_GROUP_ICON failed: " + Marshal.GetLastWin32Error());
                if (!UpdateResourceW(h, (IntPtr)24, (IntPtr)1, 0x0409, manifestBytes, (uint)manifestBytes.Length))
                    throw new Exception("UpdateResourceW RT_MANIFEST failed: " + Marshal.GetLastWin32Error());

                if (!EndUpdateResourceW(h, false))
                    throw new Exception("EndUpdateResourceW failed: " + Marshal.GetLastWin32Error());
            } catch {
                EndUpdateResourceW(h, true);
                throw;
            }
        }
    }
}
"@

# 优雅停止运行中的 FrostShell 或旧版实例
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class FrostClose {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
}
"@
foreach ($cls in 'FrostShellHost','CtmTaskbarRsHost') {
    $h = [FrostClose]::FindWindowW($cls, [NullString]::Value)
    if ($h -ne [IntPtr]::Zero) {
        [void][FrostClose]::PostMessageW($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 600
    }
}
Get-Process 'FrostShell','CTM任务栏美化','ctm-taskbar' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null
$exeOut = Join-Path $releaseDir 'FrostShell.exe'
Copy-Item "$targetRel\FrostShell.exe" $exeOut -Force
[FrostPeEmbedder]::EmbedAll($exeOut, "$repoRoot\frost-shell\FrostShell.exe.manifest")

$readmeOut = Join-Path $releaseDir '使用说明.txt'
$readmeText = @"
FrostShell 霜壳 (v1.0.2 便携版)
================================================

【使用方法】
1. 直接双击 FrostShell.exe 即可运行（已内嵌核心组件、图标与 Win11 高 DPI 清单，无需安装，不永久修改系统设置）。
2. 首次运行时会自动将运行时组件释放到 C:\ProgramData\FrostShell\ 并自动授予系统面板沙箱读取权限，确保从桌面、下载目录甚至压缩包内直接启动也能正常生效。
3. 最小化到系统托盘后：
   - 左键单击托盘图标：打开设置窗口
   - 右键单击托盘图标：快捷切换样式、单独开关五大面板、退出并还原任务栏
4. 支持静默启动参数：FrostShell.exe --silent

【主要功能】
- 任务栏 5 种样式（系统原色 / 完全透明 / 毛玻璃模糊 / 亚克力磨砂 / 纯色填充）+ 动态场景切换
- 任务栏图标鼠标悬停 GPU 弹性跳动动画（3~16 px 可调）
- Win11 五大系统面板真实 GPU 高斯模糊（独立开关 + 浓度实时调节）：
  1) 溢出托盘（隐藏图标弹出栏）
  2) 开始菜单
  3) 快捷控制中心
  4) 通知中心与日历
  5) 键盘布局（输入法切换）
- 退出软件自动无损还原任务栏与系统面板原貌，零残留。
"@
[System.IO.File]::WriteAllText($readmeOut, $readmeText, (New-Object System.Text.UTF8Encoding($false)))

Write-Host '[4/4] Creating portable ZIP package for GitHub Releases...'
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path $exeOut, $readmeOut -DestinationPath $zipPath -CompressionLevel Optimal

Get-ChildItem $releaseDir | Select-Object Name, Length, LastWriteTime
