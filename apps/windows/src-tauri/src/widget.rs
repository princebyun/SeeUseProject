use crate::events::emit_settings_updated;
use crate::models::{AppSettings, WINDOW_DASHBOARD, WINDOW_WIDGET};
use crate::storage::{AppStorage, StorageError};
use std::sync::Arc;
use tauri::{AppHandle, LogicalSize, Manager, Size};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn target_widget_size(settings: &AppSettings) -> (f64, f64) {
    if settings.widget_expanded {
        (
            settings.widget_expanded_width,
            settings.widget_expanded_height,
        )
    } else {
        (settings.widget_compact_width, settings.widget_compact_height)
    }
}

pub fn apply_widget_window_state(app: &AppHandle, settings: &AppSettings) {
    if let Some(widget_win) = app.get_webview_window(WINDOW_WIDGET) {
        let _ = widget_win.set_always_on_top(settings.widget_always_on_top);
        // When position lock (widget_click_through) is active, disable both cursor interaction and resizing.
        let _ = widget_win.set_ignore_cursor_events(settings.widget_click_through);
        let _ = widget_win.set_resizable(!settings.widget_click_through);

        let (target_width, target_height) = target_widget_size(settings);
        let should_resize = match (widget_win.inner_size(), widget_win.scale_factor()) {
            (Ok(phys), Ok(scale)) if scale > 0.0 => {
                let logical = phys.to_logical::<f64>(scale);
                (logical.width - target_width).abs() > 2.0
                    || (logical.height - target_height).abs() > 2.0
            }
            _ => true,
        };
        if should_resize {
            let _ = widget_win.set_size(Size::Logical(LogicalSize::new(
                target_width,
                target_height,
            )));
        }
    }
}

fn mutate_widget_setting(
    app: &AppHandle,
    storage: &AppStorage,
    mutate: impl FnOnce(&mut AppSettings),
) -> Result<AppSettings, StorageError> {
    let saved = storage.modify_settings(mutate)?;
    apply_widget_window_state(app, &saved);
    emit_settings_updated(app, &saved);
    Ok(saved)
}

pub fn set_click_through_state(
    app: &AppHandle,
    storage: &AppStorage,
    enabled: bool,
) -> Result<AppSettings, StorageError> {
    mutate_widget_setting(app, storage, |s| s.widget_click_through = enabled)
}

pub fn toggle_click_through_state(
    app: &AppHandle,
    storage: &AppStorage,
) -> Result<AppSettings, StorageError> {
    mutate_widget_setting(app, storage, |s| {
        s.widget_click_through = !s.widget_click_through
    })
}

pub fn set_expanded_state(
    app: &AppHandle,
    storage: &AppStorage,
    expanded: bool,
) -> Result<AppSettings, StorageError> {
    mutate_widget_setting(app, storage, |s| s.widget_expanded = expanded)
}

pub fn show_and_focus_dashboard(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(WINDOW_DASHBOARD) {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

pub fn toggle_widget_visibility(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(WINDOW_WIDGET) {
        let visible = win.is_visible().unwrap_or(false);
        if visible {
            let _ = win.hide();
        } else {
            let _ = win.show();
        }
    }
}

pub fn register_click_through_hotkey(app: &AppHandle, storage: Arc<AppStorage>) {
    let storage_clone = Arc::clone(&storage);
    // Register Ctrl+Shift+U global shortcut for click-through lock/unlock
    let _ = app.global_shortcut().on_shortcut(
        "CommandOrControl+Shift+U",
        move |app_handle, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                let _ = toggle_click_through_state(app_handle, storage_clone.as_ref());
            }
        },
    );
}
