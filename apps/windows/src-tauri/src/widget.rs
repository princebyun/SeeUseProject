use crate::events::emit_settings_updated;
use crate::models::{AppSettings, WidgetPosition, WINDOW_DASHBOARD, WINDOW_WIDGET};
use crate::storage::{AppStorage, StorageError};
use std::sync::Arc;
use std::time::Duration;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Size, WebviewWindow,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::watch;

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

/// Places and shows the widget as it was when the app ended.
pub fn restore_widget(app: &AppHandle, settings: &AppSettings) {
    let Some(widget) = app.get_webview_window(WINDOW_WIDGET) else {
        return;
    };
    // Before the size: that depends on the scale factor of the monitor.
    if let Some(position) = settings.widget_position {
        if is_reachable(&widget, position) {
            let _ = widget.set_position(PhysicalPosition::new(position.x, position.y));
        }
    }
    apply_widget_window_state(app, settings);
    if settings.widget_visible {
        let _ = widget.show();
    }
}

/// Whether a widget at `position` can be seen and dragged, i.e. its monitor is still connected.
fn is_reachable(widget: &WebviewWindow, position: WidgetPosition) -> bool {
    let (Ok(size), Ok(monitors)) = (widget.outer_size(), widget.available_monitors()) else {
        return false;
    };
    monitors
        .iter()
        .any(|monitor| shows_top_bar(*monitor.position(), *monitor.size(), position, size.width))
}

/// The widget is dragged at its top bar, so enough of that has to be on the monitor.
fn shows_top_bar(
    monitor: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    widget: WidgetPosition,
    widget_width: u32,
) -> bool {
    const MIN_WIDTH: i64 = 80;
    const MIN_HEIGHT: i64 = 30;
    let left = i64::from(monitor.x);
    let top = i64::from(monitor.y);
    let right = left + i64::from(monitor_size.width);
    let bottom = top + i64::from(monitor_size.height);
    let (x, y) = (i64::from(widget.x), i64::from(widget.y));
    let visible_width = (x + i64::from(widget_width)).min(right) - x.max(left);
    visible_width >= MIN_WIDTH && y >= top - 8 && y + MIN_HEIGHT <= bottom
}

pub fn set_widget_visible(
    app: &AppHandle,
    storage: &AppStorage,
    visible: bool,
) -> Result<AppSettings, StorageError> {
    if let Some(win) = app.get_webview_window(WINDOW_WIDGET) {
        let _ = if visible { win.show() } else { win.hide() };
    }
    let saved = storage.modify_settings(|s| s.widget_visible = visible)?;
    emit_settings_updated(app, &saved);
    Ok(saved)
}

pub fn toggle_widget_visibility(app: &AppHandle, storage: &AppStorage) {
    if let Some(win) = app.get_webview_window(WINDOW_WIDGET) {
        let visible = win.is_visible().unwrap_or(false);
        let _ = set_widget_visible(app, storage, !visible);
    }
}

/// Saves where the widget is once it stopped moving.
pub struct WidgetPositionSaver(watch::Sender<WidgetPosition>);

impl WidgetPositionSaver {
    pub fn spawn(storage: Arc<AppStorage>) -> Self {
        const SETTLE_TIME: Duration = Duration::from_millis(800);
        let (sender, mut moves) = watch::channel(WidgetPosition { x: 0, y: 0 });
        tauri::async_runtime::spawn(async move {
            while moves.changed().await.is_ok() {
                while let Ok(Ok(())) = tokio::time::timeout(SETTLE_TIME, moves.changed()).await {}
                let position = *moves.borrow();
                if let Err(err) = storage.modify_settings(|s| s.widget_position = Some(position)) {
                    crate::diagnostics::log(format_args!("widget position not saved: {err}"));
                }
            }
        });
        Self(sender)
    }

    pub fn moved_to(&self, position: PhysicalPosition<i32>) {
        /// Where Windows puts minimized windows.
        const MINIMIZED: i32 = -32_000;
        if position.x > MINIMIZED && position.y > MINIMIZED {
            let _ = self.0.send(WidgetPosition {
                x: position.x,
                y: position.y,
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn saved_position_is_used_only_while_its_monitor_shows_the_top_bar() {
        // Main monitor 1920x1080 and a second one to the left of it.
        let main = (PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1080));
        let left = (PhysicalPosition::new(-2560, -200), PhysicalSize::new(2560, 1440));
        let shown = |(position, size), x, y| shows_top_bar(position, size, WidgetPosition { x, y }, 392);

        assert!(shown(main, 0, 0));
        assert!(shown(main, 1500, 1000));
        assert!(shown(main, -300, 10), "92 px are left");
        assert!(!shown(main, -340, 10));
        assert!(!shown(main, 1900, 10));
        assert!(!shown(main, 100, 1070), "below the edge");
        assert!(!shown(main, 100, -100), "top bar above the edge");

        assert!(shown(left, -1200, 300));
        assert!(!shown(main, -1200, 300), "the second monitor was disconnected");
    }

    #[tokio::test]
    async fn position_is_saved_after_the_last_move() {
        let dir = tempdir().unwrap();
        let storage = Arc::new(AppStorage::with_base_dir(dir.path().to_path_buf()).unwrap());
        let position = || storage.get_state_snapshot().settings.widget_position;
        let saver = WidgetPositionSaver::spawn(Arc::clone(&storage));
        for x in 1..=20 {
            saver.moved_to(PhysicalPosition::new(x, -50));
        }
        saver.moved_to(PhysicalPosition::new(-32_000, -32_000));
        assert_eq!(position(), None);

        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(position(), Some(WidgetPosition { x: 20, y: -50 }));
    }
}
