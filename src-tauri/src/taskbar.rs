//! Windows 任务栏缩略图工具栏 + 自定义封面缩略图 + 托盘播放控制菜单

use tauri::AppHandle;

#[tauri::command(rename = "update_taskbar")]
pub fn update_taskbar_cmd(
    app: AppHandle,
    title: Option<String>,
    artist: Option<String>,
    cover: Option<String>,
    playing: bool,
    can_prev: bool,
    can_next: bool,
) {
    #[cfg(windows)]
    imp::update(
        &app,
        title.unwrap_or_default(),
        artist.unwrap_or_default(),
        cover.unwrap_or_default(),
        playing,
        can_prev,
        can_next,
    );
    #[cfg(not(windows))]
    {
        let _ = (app, title, artist, cover, playing, can_prev, can_next);
    }
}

/// 托盘右键菜单: 正在播放的歌 + 上一首/播放暂停/下一首 + 显示主界面/退出
pub fn tray_menu(
    app: &AppHandle,
    title: &str,
    artist: &str,
    playing: bool,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem};

    let prev = MenuItem::with_id(app, "tray-prev", "⏮  上一首", true, None::<&str>)?;
    let toggle = MenuItem::with_id(
        app,
        "tray-toggle",
        if playing { "⏸  暂停" } else { "▶  播放" },
        true,
        None::<&str>,
    )?;
    let next = MenuItem::with_id(app, "tray-next", "⏭  下一首", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let now_text = if title.is_empty() {
        "♪  未在播放".to_string()
    } else if artist.is_empty() {
        format!("♪  {}", title)
    } else {
        format!("♪  {} - {}", title, artist)
    };
    let now = MenuItem::with_id(app, "tray-now", now_text, true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let show = MenuItem::with_id(app, "show", "显示主界面", true, None::<&str>)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出 柚见音乐", true, None::<&str>)?;

    let items: [&dyn IsMenuItem<tauri::Wry>; 9] = [
        &prev, &toggle, &next, &sep1, &now, &sep2, &show, &sep3, &quit,
    ];
    Menu::with_items(app, &items)
}

#[cfg(windows)]
pub fn init(window: &tauri::WebviewWindow, app: &AppHandle) {
    imp::init(window, app);
}

#[cfg(not(windows))]
pub fn init(_window: &tauri::WebviewWindow, _app: &AppHandle) {}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    use tauri::{AppHandle, Emitter, Manager};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmInvalidateIconicBitmaps, DwmSetIconicLivePreviewBitmap, DwmSetIconicThumbnail,
        DwmSetWindowAttribute, DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, RGBQUAD,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THUMBBUTTON,
        THUMBBUTTONFLAGS, THBN_CLICKED, THBF_DISABLED, THBF_ENABLED, THBF_HIDDEN, THB_FLAGS,
        THB_ICON, THB_TOOLTIP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, GetClientRect, HICON, LR_DEFAULTCOLOR, WM_COMMAND,
    };

    const SUBCLASS_ID: usize = 0x594A_4D53; // "YJMS"
    const BTN_PREV: u32 = 1;
    const BTN_TOGGLE: u32 = 2;
    const BTN_NEXT: u32 = 3;
    const WM_DWMSENDICONICTHUMBNAIL: u32 = 0x0323;
    const WM_DWMSENDICONICLIVEPREVIEWBITMAP: u32 = 0x0324;

    static APP: OnceLock<AppHandle> = OnceLock::new();
    static ADDED: AtomicBool = AtomicBool::new(false);

    struct BtnIcons {
        prev: usize,
        play: usize,
        pause: usize,
        next: usize,
    }
    static ICONS: OnceLock<BtnIcons> = OnceLock::new();

    struct SendTaskbar(ITaskbarList3);
    unsafe impl Send for SendTaskbar {}
    static TASKBAR: OnceLock<Mutex<Option<SendTaskbar>>> = OnceLock::new();

    /// 当前歌曲封面 (RGBA 原始像素), 供 DWM 自定义任务栏缩略图使用
    struct CoverData {
        path: String,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    }
    static COVER: OnceLock<Mutex<Option<CoverData>>> = OnceLock::new();

    /// 从 .ico 字节中取第一条图标资源, 转成 HICON
    fn ico_to_hicon(bytes: &[u8]) -> Option<HICON> {
        if bytes.len() < 22 {
            return None;
        }
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        if count == 0 {
            return None;
        }
        let ent = &bytes[6..22];
        let size = u32::from_le_bytes([ent[8], ent[9], ent[10], ent[11]]) as usize;
        let off = u32::from_le_bytes([ent[12], ent[13], ent[14], ent[15]]) as usize;
        let data = bytes.get(off..off.checked_add(size)?)?;
        unsafe {
            CreateIconFromResourceEx(data, true, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR).ok()
        }
    }

    fn icons() -> &'static BtnIcons {
        ICONS.get_or_init(|| {
            let load = |b: &[u8]| ico_to_hicon(b).map(|h| h.0 as usize).unwrap_or(0);
            BtnIcons {
                prev: load(include_bytes!("../icons/taskbar/prev.ico")),
                play: load(include_bytes!("../icons/taskbar/play.ico")),
                pause: load(include_bytes!("../icons/taskbar/pause.ico")),
                next: load(include_bytes!("../icons/taskbar/next.ico")),
            }
        })
    }

    fn taskbar() -> Option<ITaskbarList3> {
        let m = TASKBAR.get_or_init(|| Mutex::new(None));
        let mut g = m.lock().ok()?;
        if g.is_none() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let tb: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_ALL).ok()?;
                tb.HrInit().ok()?;
                *g = Some(SendTaskbar(tb));
            }
        }
        g.as_ref().map(|s| s.0.clone())
    }

    fn to_hwnd(window: &tauri::WebviewWindow) -> Option<HWND> {
        let h = window.hwnd().ok()?;
        Some(HWND(h.0 as *mut c_void))
    }

    fn fill_tip(dst: &mut [u16; 260], s: &str) {
        let mut i = 0;
        for u in s.encode_utf16().take(259) {
            dst[i] = u;
            i += 1;
        }
        dst[i] = 0;
    }

    fn set_btn(
        b: &mut THUMBBUTTON,
        id: u32,
        icon: usize,
        tip: &str,
        enabled: bool,
        visible: bool,
    ) {
        b.dwMask = THB_ICON | THB_TOOLTIP | THB_FLAGS;
        b.iId = id;
        b.hIcon = HICON(icon as *mut c_void);
        fill_tip(&mut b.szTip, tip);
        let mut flags: THUMBBUTTONFLAGS = if enabled { THBF_ENABLED } else { THBF_DISABLED };
        if !visible {
            flags = flags | THBF_HIDDEN;
        }
        b.dwFlags = flags;
    }

    fn build_buttons(
        visible: bool,
        playing: bool,
        can_prev: bool,
        can_next: bool,
    ) -> [THUMBBUTTON; 3] {
        let ic = icons();
        let mut arr: [THUMBBUTTON; 3] = [
            THUMBBUTTON::default(),
            THUMBBUTTON::default(),
            THUMBBUTTON::default(),
        ];
        set_btn(&mut arr[0], BTN_PREV, ic.prev, "上一首", can_prev, visible);
        set_btn(
            &mut arr[1],
            BTN_TOGGLE,
            if playing { ic.pause } else { ic.play },
            if playing { "暂停" } else { "播放" },
            visible,
            visible,
        );
        set_btn(&mut arr[2], BTN_NEXT, ic.next, "下一首", can_next, visible);
        arr
    }

    // ---------------- DWM 自定义缩略图 (专辑封面) ----------------

    /// 把 RGBA 封面按 contain 方式画到深色背景上, 生成 32bpp 顶朝下位图
    fn render_cover_hbitmap(w: u32, h: u32) -> Option<windows::Win32::Graphics::Gdi::HBITMAP> {
        let w = w.clamp(32, 1024);
        let h = h.clamp(32, 1024);
        // 深色底 #14111c (BGRA)
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for px in buf.chunks_exact_mut(4) {
            px[0] = 0x1c;
            px[1] = 0x11;
            px[2] = 0x14;
            px[3] = 0xff;
        }

        // 取当前封面像素; 没有封面时用应用图标兜底
        let src: Option<(u32, u32, Vec<u8>)> = {
            let m = COVER.get_or_init(|| Mutex::new(None));
            let g = m.lock().ok()?;
            if let Some(c) = g.as_ref() {
                Some((c.w, c.h, c.rgba.clone()))
            } else {
                None
            }
        }
        .or_else(|| {
            let img = image::load_from_memory(include_bytes!("../icons/128x128.png"))
                .ok()?
                .to_rgba8();
            let (iw, ih) = img.dimensions();
            Some((iw, ih, img.into_raw()))
        });

        if let Some((sw, sh, rgba)) = src {
            if sw > 0 && sh > 0 {
                let scale = (w as f32 / sw as f32).min(h as f32 / sh as f32);
                let dw = ((sw as f32 * scale).round() as u32).clamp(1, w);
                let dh = ((sh as f32 * scale).round() as u32).clamp(1, h);
                if let Some(im) = image::RgbaImage::from_raw(sw, sh, rgba) {
                    let small = image::imageops::resize(
                        &im,
                        dw,
                        dh,
                        image::imageops::FilterType::Triangle,
                    );
                    let ox = (w - dw) / 2;
                    let oy = (h - dh) / 2;
                    for y in 0..dh {
                        for x in 0..dw {
                            let p = small.get_pixel(x, y).0;
                            let a = p[3] as u32;
                            let i = (((oy + y) * w + (ox + x)) * 4) as usize;
                            buf[i] = ((p[2] as u32 * a + 0x1c * (255 - a)) / 255) as u8;
                            buf[i + 1] = ((p[1] as u32 * a + 0x11 * (255 - a)) / 255) as u8;
                            buf[i + 2] = ((p[0] as u32 * a + 0x14 * (255 - a)) / 255) as u8;
                            buf[i + 3] = 255;
                        }
                    }
                }
            }
        }

        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // 顶朝下
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [RGBQUAD::default(); 1],
            };
            let hdc = GetDC(None);
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbmp =
                CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u8, buf.len());
            }
            let _ = ReleaseDC(None, hdc);
            Some(hbmp)
        }
    }

    fn respond_thumbnail(hwnd: HWND, cx: u32, cy: u32, live: bool) {
        let Some(hbmp) = render_cover_hbitmap(cx, cy) else {
            return;
        };
        unsafe {
            if live {
                let _ = DwmSetIconicLivePreviewBitmap(hwnd, hbmp, None, 0);
            } else {
                let _ = DwmSetIconicThumbnail(hwnd, hbmp, 0);
            }
            let _ = DeleteObject(hbmp);
        }
    }

    fn load_cover_file(path: &str) -> Option<(u32, u32, Vec<u8>)> {
        let p = path.trim();
        if p.is_empty() {
            return None;
        }
        let img = image::open(p).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        Some((w, h, img.into_raw()))
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        umsg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uidsubclass: usize,
        _dwrefdata: usize,
    ) -> LRESULT {
        if umsg == WM_COMMAND {
            let id = (wparam.0 & 0xFFFF) as u32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == THBN_CLICKED {
                if let Some(app) = APP.get() {
                    let action = match id {
                        BTN_PREV => "prev",
                        BTN_TOGGLE => "toggle",
                        BTN_NEXT => "next",
                        _ => "",
                    };
                    if !action.is_empty() {
                        let _ = app.emit("taskbar-action", action);
                    }
                }
                return LRESULT(0);
            }
        }
        if umsg == WM_DWMSENDICONICTHUMBNAIL {
            let lp = lparam.0 as usize;
            let cx = ((lp >> 16) & 0xFFFF) as u32;
            let cy = (lp & 0xFFFF) as u32;
            respond_thumbnail(hwnd, cx, cy, false);
            return LRESULT(0);
        }
        if umsg == WM_DWMSENDICONICLIVEPREVIEWBITMAP {
            let mut rc = RECT::default();
            let ok = GetClientRect(hwnd, &mut rc).is_ok();
            let (w, h) = if ok && rc.right > 0 && rc.bottom > 0 {
                (rc.right as u32, rc.bottom as u32)
            } else {
                (360, 360)
            };
            respond_thumbnail(hwnd, w, h, true);
            return LRESULT(0);
        }
        DefSubclassProc(hwnd, umsg, wparam, lparam)
    }

    pub fn init(window: &tauri::WebviewWindow, app: &AppHandle) {
        let _ = APP.set(app.clone());
        let Some(hwnd) = to_hwnd(window) else {
            eprintln!("[taskbar] 获取窗口句柄失败");
            return;
        };
        // 启用 DWM 自定义缩略图/实时预览位图 (悬停任务栏时显示专辑封面而不是窗口内容)
        unsafe {
            let on: i32 = 1;
            let p = &on as *const i32 as *const c_void;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_FORCE_ICONIC_REPRESENTATION, p, 4);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_HAS_ICONIC_BITMAP, p, 4);
        }
        let Some(tb) = taskbar() else {
            eprintln!("[taskbar] ITaskbarList3 初始化失败");
            return;
        };
        let buttons = build_buttons(false, false, false, false);
        match unsafe { tb.ThumbBarAddButtons(hwnd, &buttons) } {
            Ok(()) => {
                ADDED.store(true, Ordering::Relaxed);
            }
            Err(e) => {
                eprintln!("[taskbar] ThumbBarAddButtons 延后重试: {}", e);
            }
        }
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
        }
        set_tooltip(app, &tb, hwnd, "柚见音乐");
    }

    fn set_tooltip(app: &AppHandle, tb: &ITaskbarList3, hwnd: HWND, text: &str) {
        let mut w: Vec<u16> = text.encode_utf16().collect();
        w.push(0);
        unsafe {
            let _ = tb.SetThumbnailTooltip(hwnd, PCWSTR(w.as_ptr()));
        }
        if let Some(tray) = app.tray_by_id("main-tray") {
            let _ = tray.set_tooltip(Some(text));
        }
    }

    pub fn update(
        app: &AppHandle,
        title: String,
        artist: String,
        cover: String,
        playing: bool,
        can_prev: bool,
        can_next: bool,
    ) {
        let app2 = app.clone();
        let _ = app.run_on_main_thread(move || {
            // 更新封面缓存 (路径变化时才解码)
            {
                let m = COVER.get_or_init(|| Mutex::new(None));
                if let Ok(mut g) = m.lock() {
                    let changed = g.as_ref().map(|c| c.path != cover).unwrap_or(true);
                    if changed {
                        *g = load_cover_file(&cover).map(|(w, h, rgba)| CoverData {
                            path: cover.clone(),
                            w,
                            h,
                            rgba,
                        });
                    }
                }
            }

            let display = if title.is_empty() {
                "柚见音乐".to_string()
            } else if artist.is_empty() {
                format!("{} - 柚见音乐", title)
            } else {
                format!("{} - {}", title, artist)
            };

            let Some(win) = app2.get_webview_window("main") else {
                return;
            };
            let Some(hwnd) = to_hwnd(&win) else { return };

            // 任务栏预览标题/窗口标题 -> 正在播放的歌名 - 歌手
            let _ = win.set_title(&display);

            // 刷新托盘右键菜单 (显示当前歌曲 + 上一首/暂停/下一首)
            if let Some(tray) = app2.tray_by_id("main-tray") {
                if let Ok(menu) = crate::taskbar::tray_menu(&app2, &title, &artist, playing) {
                    let _ = tray.set_menu(Some(menu));
                }
            }

            if let Some(tb) = taskbar() {
                let visible = !title.is_empty();
                let buttons = build_buttons(visible, playing, can_prev, can_next);
                if ADDED.load(Ordering::Relaxed) {
                    if unsafe { tb.ThumbBarUpdateButtons(hwnd, &buttons) }.is_err() {
                        ADDED.store(false, Ordering::Relaxed);
                    }
                }
                if !ADDED.load(Ordering::Relaxed)
                    && unsafe { tb.ThumbBarAddButtons(hwnd, &buttons) }.is_ok()
                {
                    ADDED.store(true, Ordering::Relaxed);
                }
                set_tooltip(&app2, &tb, hwnd, &display);
            }

            // 让 Windows 重新请求封面缩略图
            unsafe {
                let _ = DwmInvalidateIconicBitmaps(hwnd);
            }
        });
    }
}
