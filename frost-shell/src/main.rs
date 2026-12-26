#![windows_subsystem = "windows"]

mod autostart;
mod conflict;
mod detector;
mod fluent_ui;
mod icon;
mod taskbar;
mod ui;

use frost_shared::{to_wide_null, SharedStateChannel};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, HWND_BROADCAST};

fn main() {
    // 启用每显示器高 DPI 清晰渲染
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // 单实例保护：若已在运行，则唤起已有实例的设置窗口
    let mutex_name = to_wide_null("Local\\FrostShellSingleInstance_v1");
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) };
    if let Ok(h_mutex) = mutex {
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let show_msg = ui::show_existing_instance_message();
            if show_msg != 0 {
                unsafe {
                    let _ = PostMessageW(HWND_BROADCAST, show_msg, WPARAM(0), LPARAM(0));
                }
            }
            unsafe {
                let _ = CloseHandle(h_mutex);
            }
            return;
        }
        // 保持句柄直到进程结束
        let _ = h_mutex;
    }

    let args: Vec<String> = std::env::args().collect();
    let silent = args.iter().any(|a| a == "--silent" || a == "-s");
    let open_settings = args.iter().any(|a| a == "--settings") || !silent;

    let pid = unsafe { GetCurrentProcessId() };
    let channel = Arc::new(
        SharedStateChannel::create_host(pid).expect("Failed to create shared state channel"),
    );

    ui::run_app(channel, open_settings);
}
