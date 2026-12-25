use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// 运行时动态绘制 32x32 现代半透明玻璃风任务栏图标（零外部资源依赖）
pub fn create_app_icon() -> Option<HICON> {
    const W: i32 = 32;
    const H: i32 = 32;

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: W,
            biHeight: -H, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color: HBITMAP =
            CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(hbm_color);
            return None;
        }

        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (W * H) as usize);

        for y in 0..H {
            for x in 0..W {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;

                // 圆角矩形距离场 (外框 2..30, 半径 7)
                let dist = sd_rounded_box(fx - 16.0, fy - 16.0, 14.0, 14.0, 7.0);
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    pixels[(y * W + x) as usize] = 0;
                    continue;
                }

                // 渐变背景（深蓝紫 -> 清透青蓝）
                let t = ((fx + fy) / 64.0).clamp(0.0, 1.0);
                let mut r = lerp(38.0, 16.0, t);
                let mut g = lerp(132.0, 206.0, t);
                let mut b = lerp(246.0, 232.0, t);
                let mut a = 245.0 * cov;

                // 上半玻璃高光区域
                if fy < 19.5 && dist < -1.5 {
                    let glass = ((19.5 - fy) / 18.0).clamp(0.0, 1.0) * 0.25;
                    r = lerp(r, 255.0, glass);
                    g = lerp(g, 255.0, glass);
                    b = lerp(b, 255.0, glass);
                }

                // 底部透明任务栏条（模拟 FrostShell 任务栏美化效果）
                let bar_dist = sd_rounded_box(fx - 16.0, fy - 23.5, 10.5, 3.2, 2.2);
                if bar_dist < 0.5 {
                    let bar_cov = (0.5 - bar_dist).clamp(0.0, 1.0);
                    r = lerp(r, 245.0, bar_cov * 0.88);
                    g = lerp(g, 250.0, bar_cov * 0.90);
                    b = lerp(b, 255.0, bar_cov * 0.95);
                    a = a.max(255.0 * bar_cov);
                }

                // 底部任务栏三个居中圆点（代表 Win11 居中图标）
                for cx in [11.5f32, 16.0, 20.5] {
                    let d = ((fx - cx).powi(2) + (fy - 23.5).powi(2)).sqrt() - 1.35;
                    if d < 0.5 {
                        let dot_cov = (0.5 - d).clamp(0.0, 1.0);
                        r = lerp(r, 22.0, dot_cov);
                        g = lerp(g, 92.0, dot_cov);
                        b = lerp(b, 210.0, dot_cov);
                    }
                }

                // 外描边高光
                if dist > -1.6 && dist < 0.0 {
                    r = lerp(r, 255.0, 0.30);
                    g = lerp(g, 255.0, 0.30);
                    b = lerp(b, 255.0, 0.30);
                }

                let au = (a.clamp(0.0, 255.0) as u32) & 0xFF;
                let ru = (r.clamp(0.0, 255.0) as u32) & 0xFF;
                let gu = (g.clamp(0.0, 255.0) as u32) & 0xFF;
                let bu = (b.clamp(0.0, 255.0) as u32) & 0xFF;
                // BGRA premultiplied-friendly format
                pixels[(y * W + x) as usize] = (au << 24) | (ru << 16) | (gu << 8) | bu;
            }
        }

        let mask_bytes = vec![0u8; ((W * H) / 8) as usize];
        let hbm_mask = CreateBitmap(W, H, 1, 1, Some(mask_bytes.as_ptr() as *const _));

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(hbm_mask);
        let _ = DeleteObject(hbm_color);
        icon
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}
