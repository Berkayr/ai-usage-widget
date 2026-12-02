use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use super::*;

const ID: &str = "ai-usage-tray";

pub(super) fn reconcile(app: &tauri::AppHandle, display: Option<&Display>, changed: bool) -> bool {
    let Some(display) = display else {
        drop(app.remove_tray_by_id(ID));
        return false;
    };
    let result = if let Some(icon) = app.tray_by_id(ID) {
        if changed {
            icon.set_tooltip(Some(tooltip(display)))
                .and_then(|()| icon.set_icon(Some(image(display))))
        } else {
            Ok(())
        }
    } else {
        create(app, display)
    };
    if let Err(error) = result {
        drop(app.remove_tray_by_id(ID));
        super::unavailable(&error.to_string());
        return false;
    }
    true
}

fn image(display: &Display) -> Image<'static> {
    Image::new_owned(model::icon(32, display.percent, display.style), 32, 32)
}

fn tooltip(display: &Display) -> String {
    // Shell_NotifyIcon reserves 128 UTF-16 code units including the terminator.
    let mut consumed = 0;
    display
        .tooltip
        .chars()
        .take_while(|c| {
            consumed += c.len_utf16();
            consumed <= 127
        })
        .collect()
}

pub(super) fn register_menu(app: &tauri::AppHandle) {
    app.on_menu_event(|app, event| {
        let index = event
            .id()
            .as_ref()
            .strip_prefix(&format!("{ID}-"))
            .and_then(|id| id.parse::<usize>().ok());
        if let Some((_, command)) = index.and_then(|i| MENU.get(i)) {
            let point = app
                .tray_by_id(ID)
                .and_then(|tray| tray.rect().ok().flatten())
                .map(|rect| {
                    let p = rect.position.to_physical::<i32>(1.);
                    let size = rect.size.to_physical::<i32>(1.);
                    (p.x + size.width / 2, p.y + size.height / 2)
                });
            action(app, *command, point);
        }
    });
}

fn create(app: &tauri::AppHandle, display: &Display) -> tauri::Result<()> {
    let menu = Menu::new(app)?;
    for (index, (label, _)) in MENU.iter().enumerate() {
        let item = MenuItem::with_id(app, format!("{ID}-{index}"), *label, true, None::<&str>)?;
        menu.append(&item)?;
    }
    TrayIconBuilder::with_id(ID)
        .icon(image(display))
        .tooltip(tooltip(display))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                position,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                action(
                    tray.app_handle(),
                    Action::Toggle,
                    Some((position.x.round() as i32, position.y.round() as i32)),
                );
            }
        })
        .build(app)?;
    Ok(())
}
