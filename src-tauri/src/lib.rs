// youzi-qq-music 核心库
// 模块划分:
//   qmc2      - QMC2 解密算法 (MapCipher / RC4Cipher / TEA / parse_ekey)
//   footer    - musicex 容器 footer 解析
//   process   - Windows 进程内存扫描 (抓 authst / uin)
//   api       - QQ 音乐接口 (搜索 / 下载链接 / ekey)
//   download  - 下载 + 解密 + 转码流水线

pub mod api;
pub mod config;
pub mod download;
pub mod footer;
pub mod library;
pub mod playlist;
pub mod qqlist;
pub mod netease;
pub mod process;
pub mod qmc2;
pub mod taskbar;

use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! youjmusic is running", name)
}

/// 前端保存完进度后调用, 真正退出进程
#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            quit_app,
            taskbar::update_taskbar_cmd,
            // 搜索
            api::search_song,
            // 登录态
            process::grab_login_state_cmd,
            // 下载
            download::download_and_unlock_cmd,
            // footer
            footer::parse_footer_cmd,
            // 本地库
            library::scan_local_audio_cmd,
            library::read_lyric_cmd,
            library::delete_local_track_cmd,
            library::reorder_local_tracks_cmd,
            library::open_folder_cmd,
            library::find_duplicate_tracks_cmd,
            library::cleanup_duplicate_tracks_cmd,
            // 设置
            config::get_settings_cmd,
            config::save_settings_cmd,
            config::migrate_output_dir_cmd,
            // 歌单
            playlist::list_playlists_cmd,
            playlist::create_playlist_cmd,
            playlist::rename_playlist_cmd,
            playlist::delete_playlist_cmd,
            playlist::list_playlist_tracks_cmd,
            playlist::add_track_to_playlist_cmd,
            playlist::remove_track_from_playlist_cmd,
            playlist::set_playlist_cover_cmd,
            playlist::reorder_playlist_tracks_cmd,
            playlist::mark_playlist_track_downloaded_cmd,
            playlist::reorder_playlists_cmd,
            // QQ 音乐歌单导入
            qqlist::list_qq_playlists_cmd,
            qqlist::import_qq_playlist_cmd,
            qqlist::download_playlist_tracks_cmd,
            // 网易云音乐
            netease::grab_netease_login_cmd,
            netease::list_netease_playlists_cmd,
            netease::import_netease_playlist_cmd,
            netease::search_netease_cmd,
            netease::download_netease_cmd,
        ])
        .setup(|app| {
            // 诊断：列出所有窗口及其 URL
            if let Some(win) = app.get_webview_window("main") {
                let url = win.url();
                println!("[diag] main window found, url = {:?}", url);
                // 任务栏缩略图工具栏 (上一首 / 播放暂停 / 下一首)
                taskbar::init(&win, app.handle());
            } else {
                println!("[diag] WARNING: main window NOT found!");
                let wins = app.webview_windows();
                println!("[diag] available windows: {:?}", wins.keys().collect::<Vec<_>>());
            }

            // 系统托盘: 关闭窗口只隐藏到后台, 右键托盘菜单「退出」才真正退出
            // 托盘菜单同时显示正在播放的歌曲 + 上一首/播放暂停/下一首 (与任务栏一致)
            let menu = taskbar::tray_menu(app.handle(), "", "", false)?;
            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .tooltip("柚见音乐")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" | "tray-now" => show_main_window(app),
                    "tray-prev" => {
                        let _ = app.emit("taskbar-action", "prev");
                    }
                    "tray-toggle" => {
                        let _ = app.emit("taskbar-action", "toggle");
                    }
                    "tray-next" => {
                        let _ = app.emit("taskbar-action", "next");
                    }
                    "quit" => {
                        // 先通知前端保存当前播放进度, 再退出; 兜底 600ms 后强制退出
                        let _ = app.emit("app-quit-requested", ());
                        let app2 = app.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(600));
                            app2.exit(0);
                        });
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            if win.is_visible().unwrap_or(false) && !win.is_minimized().unwrap_or(false) {
                                let _ = win.set_focus();
                            } else {
                                show_main_window(app);
                            }
                        }
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // 点右上角关闭: 不退出, 隐藏到托盘后台继续运行
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
