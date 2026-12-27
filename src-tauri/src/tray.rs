//! System tray with quick hardware actions and destroy-on-close window recreation.

use crate::commands::BackendState;
use crate::protocol::OutputTarget;
use crate::state::WindowBounds;
use crate::system::is_system_taskbar_light;
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    App, AppHandle, Manager, PhysicalPosition, PhysicalSize, Position, Size, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Validate that saved window bounds have a reasonable size and that at least a grab-able
/// portion of the titlebar overlaps one of the currently connected monitors.
pub fn validate_window_bounds(
    bounds: WindowBounds,
    monitors: &[MonitorRect],
) -> Option<WindowBounds> {
    if bounds.width < 600
        || bounds.height < 400
        || bounds.x <= -10000
        || bounds.y <= -10000
        || monitors.is_empty()
    {
        return None;
    }

    let win_left = i64::from(bounds.x);
    let win_right = win_left + i64::from(bounds.width);
    let title_top = i64::from(bounds.y);
    let title_bottom = title_top + 48;

    let visible_on_any = monitors.iter().any(|m| {
        let mon_left = i64::from(m.x);
        let mon_right = mon_left + i64::from(m.width);
        let mon_top = i64::from(m.y);
        let mon_bottom = mon_top + i64::from(m.height);

        let overlap_x = win_right.min(mon_right) - win_left.max(mon_left);
        let overlap_y = title_bottom.min(mon_bottom) - title_top.max(mon_top);
        overlap_x >= 100 && overlap_y >= 24
    });

    if visible_on_any {
        Some(bounds)
    } else {
        None
    }
}

/// Restore saved physical window bounds (mixed-DPI safe) or center the window as fallback.
pub fn apply_saved_window_bounds(window: &WebviewWindow, saved: Option<WindowBounds>) {
    let monitors: Vec<MonitorRect> = window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            MonitorRect {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect();

    if let Some(b) = saved.and_then(|bounds| validate_window_bounds(bounds, &monitors)) {
        let pos = Position::Physical(PhysicalPosition::new(b.x, b.y));
        let size = Size::Physical(PhysicalSize::new(b.width, b.height));
        let _ = window.set_position(pos);
        let _ = window.set_size(size);
        // Re-apply position to counteract Windows WM_DPICHANGED adjustments across monitors.
        let _ = window.set_position(pos);
        if b.maximized {
            let _ = window.maximize();
        }
    } else {
        let _ = window.center();
    }
}

/// Show existing `"main"` window or recreate WebView2 window after `UnloadUi`.
pub fn show_or_recreate_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let is_min = window.is_minimized().unwrap_or(false);
        if is_min {
            let _ = window.unminimize();
        }
        // Validate bounds against currently connected monitors in case a display was
        // disconnected while the window was hidden in the tray.
        let monitors: Vec<MonitorRect> = window
            .available_monitors()
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
                let pos = m.position();
                let size = m.size();
                MonitorRect {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                }
            })
            .collect();
        let current_bounds = if window.is_maximized().unwrap_or(false) {
            app.try_state::<Arc<BackendState>>()
                .and_then(|b| b.saved_window_bounds())
        } else {
            window.outer_position().ok().zip(window.inner_size().ok()).map(|(p, s)| {
                WindowBounds {
                    x: p.x,
                    y: p.y,
                    width: s.width,
                    height: s.height,
                    maximized: false,
                }
            })
        };
        if let Some(b) = current_bounds {
            if validate_window_bounds(b, &monitors).is_none() {
                let _ = window.center();
            }
        }
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }

    let saved_bounds = app
        .try_state::<Arc<BackendState>>()
        .and_then(|b| b.saved_window_bounds());

    if let Ok(window) = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("G6 Renovation")
        .inner_size(1120.0, 740.0)
        .min_inner_size(1020.0, 660.0)
        .decorations(false)
        .resizable(true)
        .visible(false)
        .build()
    {
        apply_saved_window_bounds(&window, saved_bounds);
        let _ = window.show();
        let _ = window.set_focus();
    }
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
                if let Some(backend) = app.try_state::<Arc<BackendState>>() {
                    if let Some(window) = app.get_webview_window("main") {
                        backend.capture_window_bounds(&window);
                    }
                    backend.flush_window_bounds();
                    backend.mark_exiting();
                }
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

    #[test]
    fn test_validate_window_bounds() {
        let primary = MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let secondary_left = MonitorRect {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };

        let valid_primary = WindowBounds {
            x: 200,
            y: 120,
            width: 1120,
            height: 740,
            maximized: false,
        };
        assert_eq!(
            validate_window_bounds(valid_primary, &[primary]),
            Some(valid_primary)
        );

        let valid_secondary = WindowBounds {
            x: -1500,
            y: 100,
            width: 1120,
            height: 740,
            maximized: true,
        };
        assert_eq!(
            validate_window_bounds(valid_secondary, &[primary, secondary_left]),
            Some(valid_secondary)
        );

        // Disconnected secondary monitor -> rejected
        assert_eq!(validate_window_bounds(valid_secondary, &[primary]), None);

        // Windows minimized sentinel (-32000, -32000) -> rejected
        let minimized = WindowBounds {
            x: -32000,
            y: -32000,
            width: 1120,
            height: 740,
            maximized: false,
        };
        assert_eq!(validate_window_bounds(minimized, &[primary]), None);

        // Degenerate 0x0 size -> rejected
        let zero = WindowBounds {
            x: 100,
            y: 100,
            width: 0,
            height: 0,
            maximized: false,
        };
        assert_eq!(validate_window_bounds(zero, &[primary]), None);

        // Titlebar above monitor top edge -> rejected
        let above_top = WindowBounds {
            x: 200,
            y: -100,
            width: 1120,
            height: 740,
            maximized: false,
        };
        assert_eq!(validate_window_bounds(above_top, &[primary]), None);
    }
}
