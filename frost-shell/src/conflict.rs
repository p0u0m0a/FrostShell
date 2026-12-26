use frost_shared::to_wide_null;
use std::path::Path;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    KEY_WRITE,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, TerminateProcess, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

#[derive(Debug, Clone)]
pub struct ConflictProcess {
    pub pid: u32,
    pub exe_name: String,
    pub label: &'static str,
    pub is_windhawk: bool,
}

#[derive(Debug, Clone)]
pub struct ConflictAutostart {
    pub value_name: String,
    pub label: &'static str,
}

#[derive(Debug, Default, Clone)]
pub struct ConflictReport {
    pub processes: Vec<ConflictProcess>,
    pub autostart_entries: Vec<ConflictAutostart>,
    pub explorer_dlls: Vec<String>,
}

impl ConflictReport {
    pub fn has_actionable_conflicts(&self) -> bool {
        !self.processes.is_empty() || !self.autostart_entries.is_empty()
    }

    pub fn has_any(&self) -> bool {
        self.has_actionable_conflicts() || !self.explorer_dlls.is_empty()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CleanResult {
    pub killed_procs: usize,
    pub removed_runs: usize,
    pub cleaned_files: usize,
}

fn match_conflict_exe(exe_lower: &str) -> Option<(&'static str, bool)> {
    match exe_lower {
        "translucenttb.exe" => Some(("TranslucentTB（任务栏透明冲突）", false)),
        "taskbarx.exe" => Some(("TaskbarX（任务栏样式冲突）", false)),
        "roundedtb.exe" => Some(("RoundedTB（圆角任务栏冲突）", false)),
        "smarttaskbar.exe" => Some(("SmartTaskbar（自动任务栏冲突）", false)),
        "micaforeveryone.exe" => Some(("MicaForEveryone（磨砂效果冲突）", false)),
        "taskbartools.exe" => Some(("TaskbarTools（任务栏透明冲突）", false)),
        "ctm-taskbar.exe" | "ctm.exe" | "cleartaskbar.exe" => {
            Some(("CTM / ClearTaskbar（旧版任务栏工具冲突）", false))
        }
        "windhawk.exe" => Some(("Windhawk（若启用了任务栏/开始菜单 Mod 会冲突）", true)),
        _ => {
            if exe_lower.starts_with("ctm") && exe_lower.ends_with(".exe") {
                Some(("CTM 工具（旧版任务栏工具冲突）", false))
            } else if exe_lower.starts_with("startallback") || exe_lower.starts_with("startisback")
            {
                Some(("StartAllBack / StartIsBack（任务栏接管冲突）", false))
            } else {
                None
            }
        }
    }
}

fn match_conflict_run_entry(name_lower: &str, cmd_lower: &str) -> Option<&'static str> {
    if name_lower == "frostshell" || cmd_lower.contains("frostshell") {
        return None;
    }
    const PATTERNS: &[(&str, &str)] = &[
        ("translucenttb", "TranslucentTB"),
        ("taskbarx", "TaskbarX"),
        ("roundedtb", "RoundedTB"),
        ("smarttaskbar", "SmartTaskbar"),
        ("micaforeveryone", "MicaForEveryone"),
        ("taskbartools", "TaskbarTools"),
        ("ctmtaskbar", "CTMTaskbarRS"),
        ("ctm-taskbar", "CTMTaskbarRS"),
        ("cleartaskbar", "ClearTaskbar"),
    ];
    for &(pat, label) in PATTERNS {
        if name_lower.contains(pat) || cmd_lower.contains(pat) {
            return Some(label);
        }
    }
    None
}

fn scan_running_conflicts() -> Vec<ConflictProcess> {
    let mut found = Vec::new();
    let self_pid = unsafe { GetCurrentProcessId() };
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID != self_pid {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    let exe_lower = exe.to_ascii_lowercase();
                    if let Some((label, is_windhawk)) = match_conflict_exe(&exe_lower) {
                        found.push(ConflictProcess {
                            pid: entry.th32ProcessID,
                            exe_name: exe,
                            label,
                            is_windhawk,
                        });
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found
}

fn scan_autostart_conflicts() -> Vec<ConflictAutostart> {
    let mut found = Vec::new();
    let subkey = to_wide_null(RUN_SUBKEY);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return found;
        }

        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let mut data_buf = [0u16; 1024];
            let mut data_bytes = (data_buf.len() * 2) as u32;
            let mut val_type = 0u32;

            let err = RegEnumValueW(
                hkey,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut val_type),
                Some(data_buf.as_mut_ptr() as *mut u8),
                Some(&mut data_bytes),
            );
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;
            if err.is_err() {
                continue;
            }

            let val_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let data_u16_len = (data_bytes as usize / 2).min(data_buf.len());
            let cmd = String::from_utf16_lossy(&data_buf[..data_u16_len])
                .trim_end_matches('\0')
                .to_string();

            if let Some(label) =
                match_conflict_run_entry(&val_name.to_ascii_lowercase(), &cmd.to_ascii_lowercase())
            {
                found.push(ConflictAutostart {
                    value_name: val_name,
                    label,
                });
            }
        }
        let _ = RegCloseKey(hkey);
    }
    found
}

fn scan_explorer_conflict_dlls() -> Vec<String> {
    let mut found = Vec::new();
    let tray_cls = to_wide_null("Shell_TrayWnd");
    let Ok(hwnd) = (unsafe { FindWindowW(PCWSTR(tray_cls.as_ptr()), PCWSTR::null()) }) else {
        return found;
    };
    if hwnd.0.is_null() {
        return found;
    }
    let mut epid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut epid));
    }
    if epid == 0 {
        return found;
    }

    const SUSPECT_DLLS: &[&str] = &[
        "translucenttb",
        "explorerpatcher",
        "ep_taskbar",
        "startallback",
        "startisback",
        "windhawk",
    ];

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, epid)
        else {
            return found;
        };
        let mut me = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        if Module32FirstW(snap, &mut me).is_ok() {
            loop {
                let len = me
                    .szModule
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(me.szModule.len());
                let name = String::from_utf16_lossy(&me.szModule[..len]);
                let lower = name.to_ascii_lowercase();
                if SUSPECT_DLLS.iter().any(|&p| lower.contains(p)) && !found.contains(&name) {
                    found.push(name);
                }
                if Module32NextW(snap, &mut me).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found
}

/// 扫描全部可能与任务栏美化冲突的进程、开机自启项以及已注入 Explorer 的第三方 DLL
pub fn scan_conflicts() -> ConflictReport {
    ConflictReport {
        processes: scan_running_conflicts(),
        autostart_entries: scan_autostart_conflicts(),
        explorer_dlls: scan_explorer_conflict_dlls(),
    }
}

/// 轻量快速检测：仅用于状态栏提示正在运行的同类任务栏冲突软件
pub fn quick_running_conflict_label() -> Option<String> {
    let procs = scan_running_conflicts();
    procs.first().map(|p| p.exe_name.clone())
}

/// 结束已确认的冲突进程、删除对应 HKCU 自启项并清理旧版运行期 DLL 缓存
pub fn clean_conflicts(
    report: &ConflictReport,
    runtime_dir: &Path,
    active_dll_name: &str,
) -> CleanResult {
    let mut res = CleanResult::default();

    for p in &report.processes {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, p.pid) {
                if TerminateProcess(h, 0).is_ok() {
                    res.killed_procs += 1;
                }
                let _ = CloseHandle(h);
            }
        }
    }

    if !report.autostart_entries.is_empty() {
        let subkey = to_wide_null(RUN_SUBKEY);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_WRITE,
                &mut hkey,
            )
            .is_ok()
            {
                for item in &report.autostart_entries {
                    let vn = to_wide_null(&item.value_name);
                    if RegDeleteValueW(hkey, PCWSTR(vn.as_ptr())).is_ok() {
                        res.removed_runs += 1;
                    }
                }
                let _ = RegCloseKey(hkey);
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(runtime_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.starts_with("frostshell_tap") && s.ends_with(".dll") && s != active_dll_name {
                if std::fs::remove_file(entry.path()).is_ok() {
                    res.cleaned_files += 1;
                }
            }
        }
    }

    res
}
