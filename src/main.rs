#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod components;
mod models;
mod services;
mod state;
mod views;

use gpui::{
    App, Bounds, Focusable, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, prelude::*, px, size,
};
use gpui_platform::application;

use crate::components::theme;
use crate::services::http::HttpService;
use crate::services::storage::StorageService;
use crate::services::updater::UpdaterService;
use crate::state::collections::CollectionsState;
use crate::state::history::HistoryState;
use crate::state::request::RequestState;
use crate::state::settings::SettingsState;
use crate::state::tabs::TabsState;
use crate::state::updater::UpdaterState;
use crate::state::variables::VariablesState;
use crate::views::key_value_editor::register_headers_key_bindings;
use crate::views::main_view::{MainView, register_workspace_key_bindings};
use crate::views::response_panel::register_response_key_bindings;
use crate::views::text_input::register_key_bindings;

fn main() {
    #[cfg(target_os = "linux")]
    services::desktop_entry::ensure_linux_desktop_entry();
    theme::init_system_accent();
    let http_service = HttpService::default_reqwest().expect("failed to initialize HTTP service");
    let storage_service = StorageService::default_json();
    let updater_service =
        UpdaterService::default_github().expect("failed to initialize updater service");

    application().run(move |cx: &mut App| {
        theme::init_fonts(cx);
        register_key_bindings(cx);
        register_headers_key_bindings(cx);
        register_response_key_bindings(cx);
        register_workspace_key_bindings(cx);
        cx.set_global(http_service);
        cx.set_global(storage_service);
        cx.set_global(updater_service);

        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let options = WindowOptions {
            app_id: Some("rustman".to_string()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(960.0), px(620.0))),
            window_decorations: Some(WindowDecorations::Server),
            window_background: WindowBackgroundAppearance::Transparent,
            titlebar: Some(TitlebarOptions {
                title: Some("Rustman".into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        cx.open_window(options, |window, cx| {
            let collections_state = cx.new(|_| CollectionsState::new());
            collections_state.update(cx, |cols, cx| cols.load(cx));
            let history_state = cx.new(|_| HistoryState::new());
            history_state.update(cx, |hist, cx| hist.load(cx));
            let variables_state = cx.new(|_| VariablesState::new());
            variables_state.update(cx, |vars, cx| vars.load(cx));
            let settings_state = cx.new(|_| SettingsState::new());
            settings_state.update(cx, |s, cx| s.load(cx));
            let updater_state = cx.new(|_| UpdaterState::new());
            updater_state.update(cx, |upd, cx| upd.check_for_updates(cx));
            let tabs_state = cx.new(|_| TabsState::new());
            let request_state = cx.new(|_| RequestState::new());
            let view = cx.new(|cx| {
                MainView::new(
                    collections_state,
                    history_state,
                    variables_state,
                    settings_state,
                    tabs_state,
                    request_state,
                    updater_state,
                    cx,
                )
            });
            let focus = view.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            view
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
