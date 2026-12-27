//! System tray with quick hardware actions and destroy-on-close window recreation.

use crate::commands::BackendState;
use crate::protocol::OutputTarget;
use crate::system::is_system_taskbar_light;
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const TRAY_ICON_LIGHT_PNG: &[u8] = include_bytes!("../icons/tray-light.png");
const TRAY_ICON_DARK_PNG: &[u8] = include_bytes!("../icons/tray-dark.png");

pub const TRAY_ID: &str = "g6-tray";

pub const MENU_OPEN: &str = "tray_open";
pub const MENU_HP: &str = "tray_hp";
pub const MENU_SPEAKERS: &str = "tray_speakers";
pub const MENU_DIRECT: &str = "tray_direct";
pub const MENU_PROFILE_MUSIC: &str = "tray_profile_music";
pub const MENU_PROFILE_GAMING: &str = "tray_profile_gaming";
pub const MENU_PROFILE_MOVIE: &str = "tray_profile_movie";
pub const MENU_QUIT: &str = "tray_quit";

/// Show existing `"main"` window or recreate WebView2 window after destroy-on-close.
pub fn show_or_recreate_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }

    let _ = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("G6 Renovation")
        .inner_size(1120.0, 740.0)
        .min_inner_size(1020.0, 660.0)
        .decorations(false)
        .resizable(true)
        .center()
        .build();
}

pub fn tray_icon_for_theme(is_light: bool) -> tauri::Result<Image<'static>> {
    let bytes = if is_light {
        TRAY_ICON_LIGHT_PNG
    } else {
        TRAY_ICON_DARK_PNG
    };
    Ok(Image::from_bytes(bytes)?.to_owned())
}

pub fn update_tray_icon_for_theme(app: &AppHandle, is_light: bool) -> bool {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return false;
    };
    let Ok(icon) = tray_icon_for_theme(is_light) else {
        return false;
    };
    tray.set_icon(Some(icon)).is_ok()
}

pub fn setup_tray(app: &App) -> tauri::Result<Option<bool>> {
    let open_item = MenuItem::with_id(app, MENU_OPEN, "Open G6 Renovation", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let hp_item = MenuItem::with_id(app, MENU_HP, "Headphones", true, None::<&str>)?;
    let spk_item = MenuItem::with_id(app, MENU_SPEAKERS, "Speakers", true, None::<&str>)?;
    let direct_item = MenuItem::with_id(app, MENU_DIRECT, "Toggle Direct Mode", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let p_music = MenuItem::with_id(app, MENU_PROFILE_MUSIC, "Profile · Music", true, None::<&str>)?;
    let p_gaming = MenuItem::with_id(app, MENU_PROFILE_GAMING, "Profile · Gaming", true, None::<&str>)?;
    let p_movie = MenuItem::with_id(app, MENU_PROFILE_MOVIE, "Profile · Movie", true, None::<&str>)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &sep1,
            &hp_item,
            &spk_item,
            &direct_item,
            &sep2,
            &p_music,
            &p_gaming,
            &p_movie,
            &sep3,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("G6 Renovation")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => show_or_recreate_main_window(app),
            MENU_HP => {
                let app_handle = app.clone();
                let st = Arc::clone(app.state::<Arc<BackendState>>().inner());
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = st.switch_output_inner(&app_handle, OutputTarget::Headphones);
                });
            }
            MENU_SPEAKERS => {
                let app_handle = app.clone();
                let st = Arc::clone(app.state::<Arc<BackendState>>().inner());
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = st.switch_output_inner(&app_handle, OutputTarget::Speakers);
                });
            }
            MENU_DIRECT => {
                let app_handle = app.clone();
                let st = Arc::clone(app.state::<Arc<BackendState>>().inner());
                tauri::async_runtime::spawn_blocking(move || {
                    let next = !st.snapshot().hid.direct_mode;
                    let _ = st.set_direct_mode_inner(&app_handle, next);
                });
            }
            MENU_PROFILE_MUSIC | MENU_PROFILE_GAMING | MENU_PROFILE_MOVIE => {
                let profile_id = match event.id().as_ref() {
                    MENU_PROFILE_MUSIC => "music",
                    MENU_PROFILE_GAMING => "gaming",
                    _ => "movie",
                };
                let app_handle = app.clone();
                let st = Arc::clone(app.state::<Arc<BackendState>>().inner());
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = st.apply_profile_inner(&app_handle, profile_id);
                });
            }
            MENU_QUIT => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_or_recreate_main_window(tray.app_handle());
            }
        });

    let mut applied_light = None;
    let initial_light = is_system_taskbar_light();
    if let Ok(icon) = tray_icon_for_theme(initial_light) {
        builder = builder.icon(icon);
        applied_light = Some(initial_light);
    } else if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(applied_light)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tray_icons_decode_at_32px() {
        let light = tray_icon_for_theme(true).expect("light tray icon should decode");
        assert_eq!(light.width(), 32);
        assert_eq!(light.height(), 32);

        let dark = tray_icon_for_theme(false).expect("dark tray icon should decode");
        assert_eq!(dark.width(), 32);
        assert_eq!(dark.height(), 32);
    }
}
