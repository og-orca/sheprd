//! The sidebar menu's item list, labels, and activation.

// i18n: migrated
use super::Page;
use crate::{SheprdWindow, i18n::fl};
use gpui::{Context, Window};

impl SheprdWindow {
    pub(in crate::menu) fn menu_items(&self) -> Vec<&'static str> {
        let mut items = vec![
            "settings",
            "shortcuts",
            "themes",
            "increase font size", // i18n: data
            "decrease font size", // i18n: data
            "reset font size",    // i18n: data
            "command palette",    // i18n: data
            "workspaces",
            "sync spaces",        // i18n: data
            "reload GUI config",  // i18n: data
            "app updates",        // i18n: data
            "preview app update", // i18n: data
            "GitHub sign-in",     // i18n: data
            "about",
        ];
        if self.live.status.is_connected() {
            items.push("reload daemon config"); // i18n: data
        }
        items.extend(self.release_notes_item());
        items.push(
            if self.endpoints[self.selected_endpoint]
                .connection
                .handle
                .is_some()
            {
                "detach"
            } else {
                "reconnect"
            },
        );
        items
    }

    pub(in crate::menu) fn activate_menu(
        &mut self,
        item: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match item {
            "GitHub sign-in" => self.menu.page = Some(Page::GitHub), // i18n: data
            "about" => self.open_about(window, cx),
            "settings" => self.open_preferences(window, cx),
            "shortcuts" => self.open_keybinds(window, cx),
            "themes" => self.open_theme_picker(window, cx),
            // i18n: data
            "increase font size" | "decrease font size" | "reset font size" => {
                use crate::config::FONT_SIZE_STEP;
                let size = match item {
                    "increase font size" => self.config.terminal.size + FONT_SIZE_STEP, // i18n: data
                    "decrease font size" => self.config.terminal.size - FONT_SIZE_STEP, // i18n: data
                    _ => self.configured_terminal_size,
                };
                // `command` refuses to act while a page is open, so apply here.
                self.set_terminal_font_size(size, cx);
                self.dismiss_menu(window, cx);
            }
            "command palette" => self.open_palette(crate::palette::Filter::All, window, cx), // i18n: data
            "workspaces" => self.open_palette(crate::palette::Filter::Navigation, window, cx),
            // i18n: data
            "sync spaces" => {
                if !self.open_sync_spaces(window, cx) {
                    self.dismiss_menu(window, cx);
                }
            }
            "update ready" | "what's new" => self.menu.page = Some(Page::Update), // i18n: data
            "app updates" => self.open_app_update(false, window, cx),             // i18n: data
            "preview app update" => self.open_app_update(true, window, cx),       // i18n: data
            "reload GUI config" => self.reload_gui_config(window, cx),            // i18n: data
            // i18n: data
            "reload daemon config" => {
                self.reload_daemon_config();
                self.dismiss_menu(window, cx);
            }
            "detach" => {
                self.detach_endpoint(cx);
                self.dismiss_menu(window, cx);
            }
            "reconnect" => {
                self.reconnect(cx);
                self.dismiss_menu(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

/// What the menu shows for `item`, one of [`SheprdWindow::menu_items`]'
/// keys, which stay English as its selectors and dispatch do.
pub(super) fn menu_item_label(item: &str) -> String {
    match item {
        "settings" => fl!("menu-chrome-settings"),
        "shortcuts" => fl!("menu-chrome-shortcuts"),
        "themes" => fl!("menu-chrome-themes"),
        "increase font size" => fl!("menu-chrome-increase-font-size"), // i18n: data
        "decrease font size" => fl!("menu-chrome-decrease-font-size"), // i18n: data
        "reset font size" => fl!("menu-chrome-reset-font-size"),       // i18n: data
        "command palette" => fl!("menu-chrome-command-palette"),       // i18n: data
        "workspaces" => fl!("menu-chrome-workspaces"),
        "sync spaces" => fl!("menu-chrome-sync-spaces"), // i18n: data
        "reload GUI config" => fl!("menu-chrome-reload-gui-config"), // i18n: data
        "app updates" => fl!("menu-chrome-app-updates"), // i18n: data
        "preview app update" => fl!("menu-chrome-preview-app-update"), // i18n: data
        "GitHub sign-in" => fl!("menu-chrome-github-sign-in"), // i18n: data
        "about" => fl!("menu-chrome-about"),
        "reload daemon config" => fl!("menu-chrome-reload-daemon-config"), // i18n: data
        "update ready" => fl!("menu-chrome-update-ready"),                 // i18n: data
        "what's new" => fl!("menu-chrome-whats-new"),                      // i18n: data
        "detach" => fl!("menu-chrome-detach"),
        "reconnect" => fl!("menu-chrome-reconnect"),
        item => item.to_owned(),
    }
}
