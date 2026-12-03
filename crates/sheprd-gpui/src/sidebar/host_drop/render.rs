//! Rendering for D2 host drop cards (with nested worktree pills) and inline
//! upload progress sweeps / action chips on host headers and workspace rows.

use super::{
    DropJob, DropPhase, DropRowKey, HostDropTarget, MAX_WORKTREE_PILLS, RAIL_DROP_DRAWER_WIDTH,
};
use crate::{
    SheprdWindow,
    config::{Theme, mix},
    direction::Logical,
    fonts::StyledFont,
    i18n::fl,
    sidebar::{label_text, layout::SidebarLook, line_height, workspaces::workspace_label},
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// Replaces the Spaces scroll list while local files are dragged over the
    /// sidebar, presenting every remote host as a generous D2 drop card with
    /// its open worktrees tucked inside as sub-targets.
    pub(in crate::sidebar) fn render_host_drop_zones(
        &self,
        look: SidebarLook,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let font = &self.config.sidebar;
        let pad_x = look.content_x().max(8.);
        let mut list = div()
            .id("host-drop-zones")
            .debug_selector(|| "host-drop-zones".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(pad_x))
            .py(px(6.))
            .gap(px(8.))
            .child(
                div()
                    .debug_selector(|| "host-drop-heading".into())
                    .text_size(px((font.size * 0.85).round()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.primary()))
                    .child(fl!("sidebar-drop-heading")),
            );

        for (endpoint_index, endpoint) in self.displayed_devices() {
            if endpoint.id == crate::endpoint::LOCAL || !self.device_visible(&endpoint.id) {
                continue;
            }
            list = list.child(self.render_host_drop_card(endpoint_index, endpoint, cx));
        }
        list
    }

    /// Pop-out D2 host drop drawer anchored beside the collapsed sidebar rail.
    pub(crate) fn render_rail_drop_drawer(
        &self,
        rail_width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let font = &self.config.sidebar;
        let look = crate::sidebar::layout::for_config(&self.config, self.fill());
        div()
            .id("rail-host-drop-drawer")
            .debug_selector(|| "rail-host-drop-drawer".into())
            .occlude()
            .absolute()
            .top_0()
            .bottom_0()
            .inset_s(px(rail_width))
            .w(px(RAIL_DROP_DRAWER_WIDTH))
            .flex()
            .flex_col()
            .bg(self.fill().panel(theme.sidebar_background()))
            .border_e(px(1.))
            .border_color(rgb(theme.primary()))
            .text_font(font)
            .text_size(px(font.size))
            .line_height(px(line_height(font)))
            .text_color(rgb(theme.foreground))
            .on_drag_move(
                cx.listener(|this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                    this.note_sidebar_file_drag(true, cx);
                }),
            )
            .child(self.render_host_drop_zones(look, cx))
    }

    fn render_host_drop_card(
        &self,
        endpoint_index: usize,
        endpoint: &crate::endpoint::Endpoint,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let font = &self.config.sidebar;
        let endpoint_id = endpoint.id.clone();
        let connected = endpoint.live.status.is_connected();
        let supported = crate::core_terminals::files::can_deliver(&endpoint.connection.target);
        let droppable = endpoint.enabled && connected && supported;

        let origin = (self.config.show_device_icons && self.config.layout.mode.device_icons())
            .then(|| crate::endpoint::origin::Origin::of(&endpoint.connection.target));
        let icon_size = (font.size * 0.9).round();

        let status_dot_color = if !endpoint.enabled {
            theme.muted
        } else if connected {
            crate::menu::online(theme)
        } else {
            theme.muted
        };

        let header = div()
            .row()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .size(px(7.))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb(status_dot_color)),
            )
            .when_some(origin, |row, origin| {
                row.child(
                    div().size(px(icon_size)).flex_none().child(
                        svg()
                            .path(origin.icon())
                            .size_full()
                            .text_color(rgb(if droppable {
                                theme.subtext()
                            } else {
                                theme.muted
                            })),
                    ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if droppable {
                        theme.foreground
                    } else {
                        theme.muted
                    }))
                    .child(label_text(&endpoint.label)),
            );

        if !droppable {
            let reason = if !endpoint.enabled {
                fl!("sidebar-drop-paused")
            } else if !connected {
                fl!("sidebar-drop-offline")
            } else {
                fl!("sidebar-drop-unsupported")
            };
            return div()
                .id(SharedString::from(format!("host-drop-card-{endpoint_id}")))
                .debug_selector(|| format!("host-drop-card-{endpoint_id}"))
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_dashed()
                .border_color(rgb(theme.active))
                .bg(rgb(mix(theme.sidebar_background(), theme.surface, 35)))
                .opacity(0.6)
                .child(header)
                .child(
                    div()
                        .text_size(px((font.size * 0.85).round()))
                        .text_color(rgb(theme.muted))
                        .child(reason),
                );
        }

        // Collect open worktrees/workspaces for this host to show as nested pills.
        let mut worktrees: Vec<(String, String, String)> = Vec::new();
        for (_, session) in self.sidebar_sessions(endpoint_index, cx).keyed() {
            for ws in &session.workspaces {
                if ws.cwd.is_empty() {
                    continue;
                }
                worktrees.push((
                    ws.id.clone(),
                    workspace_label(ws, false).to_owned(),
                    ws.cwd.clone(),
                ));
            }
        }
        let hidden_count = worktrees.len().saturating_sub(MAX_WORKTREE_PILLS);
        let visible_worktrees = worktrees.into_iter().take(MAX_WORKTREE_PILLS);

        let drop_endpoint_id = endpoint_id.clone();
        let primary = theme.primary();
        let resting_bg = mix(theme.surface, primary, 8);
        let resting_border = mix(theme.active, primary, 55);
        let hover_bg = mix(theme.surface, primary, 22);

        let mut card = div()
            .id(SharedString::from(format!("host-drop-card-{endpoint_id}")))
            .debug_selector(|| format!("host-drop-card-{endpoint_id}"))
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(10.))
            .py(px(9.))
            .rounded(px(9.))
            .border_1()
            .border_dashed()
            .border_color(rgb(resting_border))
            .bg(rgb(resting_bg))
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.border_color(rgb(primary)).bg(rgb(hover_bg))
            })
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                this.start_host_drop(
                    HostDropTarget::Host {
                        endpoint_id: drop_endpoint_id.clone(),
                    },
                    paths.paths().to_vec(),
                    cx,
                );
            }))
            .child(header)
            .child(
                div()
                    .row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(px((font.size * 0.85).round()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.subtext()))
                            .child(format!("→ {}", fl!("sidebar-drop-inbox"))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(primary))
                            .child(fl!("sidebar-drop-here")),
                    ),
            );

        let mut pills = div().flex().flex_col().gap(px(4.));
        let mut any_pill = false;
        let online_color = crate::menu::online(theme);
        let pill_bg = theme.sidebar_background();
        let pill_hover_bg = mix(pill_bg, online_color, 18);
        for (ws_id, ws_name, ws_cwd) in visible_worktrees {
            any_pill = true;
            let ep_id = endpoint_id.clone();
            let drop_ws_id = ws_id.clone();
            let drop_cwd = ws_cwd.clone();
            pills = pills.child(
                div()
                    .id(SharedString::from(format!(
                        "host-drop-ws-{endpoint_id}-{ws_id}"
                    )))
                    .debug_selector(|| format!("host-drop-ws-{endpoint_id}-{ws_id}"))
                    .row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .px(px(7.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(theme.active))
                    .bg(rgb(pill_bg))
                    .text_size(px((font.size * 0.85).round()))
                    .drag_over::<ExternalPaths>(move |style, _, _, _| {
                        style.border_color(rgb(online_color)).bg(rgb(pill_hover_bg))
                    })
                    .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                        cx.stop_propagation();
                        this.start_host_drop(
                            HostDropTarget::Workspace {
                                endpoint_id: ep_id.clone(),
                                workspace_id: drop_ws_id.clone(),
                                path: drop_cwd.clone(),
                            },
                            paths.paths().to_vec(),
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.foreground))
                            .child(format!("↳ {ws_name}")),
                    ),
            );
        }
        if hidden_count > 0 {
            pills = pills.child(
                div()
                    .px(px(4.))
                    .text_size(px((font.size * 0.8).round()))
                    .text_color(rgb(theme.muted))
                    .child(fl!("sidebar-drop-more-worktrees", count = hidden_count)),
            );
        }
        if any_pill {
            card = card.child(pills);
        }
        card
    }

    /// Full-height translucent progress wash painted behind a host header or
    /// workspace row while a drop upload is running, done, or failed.
    pub(crate) fn inline_drop_bg(&self, key: &DropRowKey) -> Option<Div> {
        let job = self.host_drops.job(key)?;
        let theme = &self.theme;
        let fill_color = inline_wash_color(job, theme);
        let fraction = job.fraction().clamp(0.04, 1.);
        Some(
            div()
                .debug_selector(|| format!("inline-drop-bg-{}", key_slug(key)))
                .absolute()
                .top_0()
                .bottom_0()
                .inset_s(px(0.))
                .w(relative(fraction))
                .rounded(px(6.))
                .bg(fill_color),
        )
    }

    /// Compact inline controls (`64% ×`, `Copy path ×`, or `Failed Retry ×`)
    /// placed on a host header or workspace row with an active/recent drop,
    /// paired with their estimated width so the host label yields cleanly.
    pub(crate) fn inline_drop_controls(
        &self,
        key: &DropRowKey,
        cx: &mut Context<Self>,
    ) -> Option<(f32, Div)> {
        let job = self.host_drops.job(key)?;
        let theme = &self.theme;
        let font = &self.config.sidebar;
        let chip_size = (font.size * 0.82).round().max(10.);
        let glyph = crate::sidebar::metrics::glyph_width(font) * chip_size / font.size;
        let chip_width = |label: &str| (label.chars().count() as f32 * glyph + 12.).ceil();
        let slug = key_slug(key);
        let row = div()
            .debug_selector(|| format!("inline-drop-controls-{slug}"))
            .row()
            .items_center()
            .gap(px(4.))
            .flex_none()
            .text_size(px(chip_size));

        match &job.phase {
            DropPhase::Running { .. } => {
                let percent = (job.fraction() * 100.).round() as u64;
                let pct_text = fl!("sidebar-drop-percent", percent = percent);
                let width = (pct_text.chars().count() as f32 * glyph).ceil() + 4. + chip_width("×");
                let cancel_key = key.clone();
                Some((
                    width,
                    row.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.primary()))
                            .child(pct_text),
                    )
                    .child(inline_chip_button(
                        format!("inline-drop-cancel-{slug}"),
                        "×",
                        theme.subtext(),
                        theme.active,
                        fl!("sidebar-drop-cancel"),
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.cancel_host_drop(&cancel_key, cx);
                        }),
                    )),
                ))
            }
            DropPhase::Done { copied, .. } => {
                let copy_key = key.clone();
                let dismiss_key = key.clone();
                let ok_color = crate::menu::online(theme);
                let label = if *copied {
                    fl!("sidebar-drop-copied")
                } else {
                    fl!("sidebar-drop-copy-path")
                };
                let width = chip_width(&label) + 4. + chip_width("×");
                Some((
                    width,
                    row.child(inline_chip_button(
                        format!("inline-drop-copy-{slug}"),
                        &label,
                        ok_color,
                        mix(theme.surface, ok_color, 18),
                        label.clone(),
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.copy_host_drop_path(&copy_key, cx);
                        }),
                    ))
                    .child(inline_chip_button(
                        format!("inline-drop-dismiss-{slug}"),
                        "×",
                        theme.muted,
                        theme.active,
                        fl!("sidebar-drop-dismiss"),
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.dismiss_host_drop(&dismiss_key, cx);
                        }),
                    )),
                ))
            }
            DropPhase::Failed { message } => {
                let retry_key = key.clone();
                let dismiss_key = key.clone();
                let danger = crate::menu::danger(theme);
                let failed_label = fl!("sidebar-drop-failed");
                let retry_label = fl!("sidebar-drop-retry");
                let width = (failed_label.chars().count() as f32 * glyph).ceil()
                    + 4.
                    + chip_width(&retry_label)
                    + 4.
                    + chip_width("×");
                Some((
                    width,
                    row.child(div().text_color(danger).child(failed_label))
                        .child(inline_chip_button(
                            format!("inline-drop-retry-{slug}"),
                            &retry_label,
                            theme.foreground,
                            theme.active,
                            message.clone(),
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.retry_host_drop(&retry_key, cx);
                            }),
                        ))
                        .child(inline_chip_button(
                            format!("inline-drop-dismiss-{slug}"),
                            "×",
                            theme.muted,
                            theme.active,
                            fl!("sidebar-drop-dismiss"),
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.dismiss_host_drop(&dismiss_key, cx);
                            }),
                        )),
                ))
            }
        }
    }
}

fn inline_wash_color(job: &DropJob, theme: &Theme) -> Rgba {
    let base = match &job.phase {
        DropPhase::Running { .. } => theme.primary(),
        DropPhase::Done { .. } => crate::menu::online(theme),
        DropPhase::Failed { .. } => theme.palette[9],
    };
    rgba((base << 8) | 0x30)
}

fn key_slug(key: &DropRowKey) -> String {
    match key {
        DropRowKey::Host(endpoint_id) => format!("host-{endpoint_id}"),
        DropRowKey::Workspace {
            endpoint_id,
            workspace_id,
        } => format!("ws-{endpoint_id}-{workspace_id}"),
    }
}

fn inline_chip_button(
    id: String,
    label: &str,
    fg: u32,
    bg: u32,
    aria: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let selector = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || selector.clone())
        .aria_label(aria)
        .px(px(5.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .on_click(on_click)
        .child(label.to_owned())
}
