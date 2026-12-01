//! Rendering the Sync Spaces and Sync Project confirmation & progress dialog.

// i18n: migrated
use super::{Stage, StepKind, SyncScope};
use crate::{
    SheprdWindow,
    config::corners,
    i18n::fl,
    progress::{Progress, bar},
};
use gpui::{prelude::*, *};
use sheprd_remote::spaces_sync::{Action, Plan};

/// Operations listed explicitly before summarizing the remainder.
const LISTED: usize = 10;

impl SheprdWindow {
    pub(crate) fn render_sync_spaces(&self, cx: &mut Context<Self>) -> Div {
        let Some(sync) = self.spaces_sync.as_ref() else {
            return div();
        };
        match &sync.stage {
            Stage::ChoosingHost {
                candidates,
                selected,
            } => self.render_sync_choose_host(&sync.scope, candidates, *selected, cx),
            Stage::Scanning { hosts } => self.render_sync_scanning(&sync.scope, *hosts, cx),
            Stage::Ready(plan) => self.render_sync_ready(&sync.scope, plan, cx),
            Stage::Running {
                done,
                total,
                current_host,
                current_space,
                kind,
                ..
            } => self.render_sync_running(*done, *total, current_host, current_space, *kind, cx),
            Stage::Failed(message) => self.render_sync_failed(message, cx),
        }
    }

    fn render_sync_choose_host(
        &self,
        scope: &SyncScope,
        candidates: &[(String, String)],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let (project, source) = match scope {
            SyncScope::Project {
                project_label,
                source_host_label,
                ..
            } => (project_label.as_str(), source_host_label.as_str()),
            SyncScope::AllHosts { .. } => ("", ""),
        };
        let rows = candidates.iter().enumerate().map(|(index, (_, label))| {
            let is_selected = index == selected;
            div()
                .id(("sync-spaces-host", index))
                .debug_selector(move || format!("sync-spaces-host-{index}"))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(corners::CONTROL))
                .when(is_selected, |row| row.bg(rgb(theme.active)))
                .hover(|row| row.bg(rgb(theme.active)))
                .cursor_pointer()
                .child(label.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.choose_sync_host(index, cx);
                }))
        });
        div()
            .debug_selector(|| "sync-spaces-choose-host".into())
            .flex()
            .flex_col()
            .p(px(8.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("sync-spaces-choose-title", project = project)),
            )
            .child(div().text_color(rgb(theme.subtext())).child(fl!(
                "sync-spaces-choose-note",
                project = project,
                source = source
            )))
            .child(div().flex().flex_col().gap(px(4.)).children(rows))
            .child(
                div().flex().justify_end().child(
                    div()
                        .id("sync-spaces-cancel")
                        .debug_selector(|| "sync-spaces-cancel".into())
                        .p(px(6.))
                        .cursor_pointer()
                        .child(fl!("sync-spaces-cancel"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.cancel_sync_spaces(window, cx);
                        })),
                ),
            )
    }

    fn render_sync_scanning(&self, scope: &SyncScope, hosts: usize, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let (title, note) = match scope {
            SyncScope::AllHosts { include_worktrees } => (
                fl!("sync-spaces-scanning", count = hosts),
                if *include_worktrees {
                    fl!("sync-spaces-scanning-note-worktrees")
                } else {
                    fl!("sync-spaces-scanning-note")
                },
            ),
            SyncScope::Project {
                project_label,
                source_host_label,
                destination_host_label,
                ..
            } => (
                fl!(
                    "sync-spaces-scanning-project",
                    project = project_label.as_str(),
                    source = source_host_label.as_str(),
                    destination = destination_host_label.as_deref().unwrap_or("")
                ),
                fl!("sync-spaces-scanning-note-worktrees"),
            ),
        };
        div()
            .debug_selector(|| "sync-spaces-scanning".into())
            .flex()
            .flex_col()
            .p(px(8.))
            .gap(px(12.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(bar(
                "sync-spaces-scan-bar",
                Progress::Busy,
                crate::menu::accent(theme).into(),
                rgb(theme.active).into(),
            ))
            .child(div().text_color(rgb(theme.subtext())).child(note))
            .child(
                div().flex().justify_end().child(
                    div()
                        .id("sync-spaces-cancel")
                        .debug_selector(|| "sync-spaces-cancel".into())
                        .p(px(6.))
                        .cursor_pointer()
                        .child(fl!("sync-spaces-cancel"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.cancel_sync_spaces(window, cx);
                        })),
                ),
            )
    }

    fn render_sync_ready(&self, scope: &SyncScope, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let rest = plan.operations.len().saturating_sub(LISTED);
        let project_mode = matches!(scope, SyncScope::Project { .. });
        let rows = plan.operations.iter().take(LISTED).map(|op| {
            let badge = match op.action {
                Action::OpenExisting => fl!("sync-spaces-action-open"),
                Action::Clone { .. } => fl!("sync-spaces-action-clone"),
                Action::CreateWorktree { .. } => fl!("sync-spaces-action-worktree"),
            };
            let title = match (&op.repo_label, project_mode) {
                (Some(_), true) | (None, true) => op.space_label.clone(),
                (Some(repo), false) => format!("{} · {} / {}", op.host_label, repo, op.space_label),
                (None, false) => format!("{} · {}", op.host_label, op.space_label),
            };
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(div().truncate().child(title))
                .child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(corners::SMALL))
                        .bg(rgb(theme.active))
                        .text_color(rgb(theme.subtext()))
                        .child(badge),
                )
        });
        let errors = plan.errors.iter().take(3).map(|error| {
            div().text_color(rgb(theme.muted)).child(fl!(
                "sync-spaces-host-error",
                host = error.host_label.clone(),
                error = error.message.clone()
            ))
        });

        let title = match scope {
            SyncScope::AllHosts { .. } => fl!("sync-spaces-title"),
            SyncScope::Project {
                project_label,
                destination_host_label,
                ..
            } => fl!(
                "sync-spaces-project-title",
                project = project_label.as_str(),
                host = destination_host_label.as_deref().unwrap_or("")
            ),
        };
        let summary = ready_summary(scope, plan);
        let include_worktrees = match scope {
            SyncScope::AllHosts { include_worktrees } => Some(*include_worktrees),
            SyncScope::Project { .. } => None,
        };
        let dirty = plan.dirty_worktree_count();
        let note = match scope {
            SyncScope::AllHosts {
                include_worktrees: false,
            } => fl!("sync-spaces-note"),
            SyncScope::AllHosts {
                include_worktrees: true,
            }
            | SyncScope::Project { .. } => fl!("sync-spaces-note-worktrees"),
        };

        div()
            .debug_selector(|| "sync-spaces-ready".into())
            .flex()
            .flex_col()
            .p(px(8.))
            .gap(px(12.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .when_some(include_worktrees, |panel, checked| {
                panel.child(
                    div()
                        .id("sync-spaces-worktrees-toggle")
                        .debug_selector(|| "sync-spaces-worktrees-toggle".into())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(theme.active))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_sync_worktrees(cx);
                        }))
                        .child(
                            div()
                                .size(px(14.))
                                .rounded(px(corners::SMALL))
                                .border_1()
                                .border_color(rgb(theme.muted))
                                .when(checked, |box_el| {
                                    box_el
                                        .bg(crate::menu::accent(theme))
                                        .border_color(crate::menu::accent(theme))
                                }),
                        )
                        .child(fl!("sync-spaces-include-worktrees")),
                )
            })
            .child(div().text_color(rgb(theme.subtext())).child(summary))
            .when(!plan.operations.is_empty(), |panel| {
                panel.child(div().flex().flex_col().gap(px(4.)).children(rows).when(
                    rest > 0,
                    |list| {
                        list.child(
                            div()
                                .text_color(rgb(theme.muted))
                                .child(fl!("sync-spaces-more", count = rest)),
                        )
                    },
                ))
            })
            .when(dirty > 0, |panel| {
                panel.child(
                    div()
                        .text_color(rgb(theme.muted))
                        .child(fl!("sync-spaces-dirty-worktrees", count = dirty)),
                )
            })
            .when(!plan.skipped.is_empty(), |panel| {
                panel.child(div().text_color(rgb(theme.muted)).child(fl!(
                    "sync-spaces-skipped-summary",
                    count = plan.skipped.len()
                )))
            })
            .when(!plan.errors.is_empty(), |panel| {
                panel.child(div().flex().flex_col().gap(px(4.)).children(errors))
            })
            .when(!plan.operations.is_empty(), |panel| {
                panel.child(div().text_color(rgb(theme.subtext())).child(note))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("sync-spaces-cancel")
                            .debug_selector(|| "sync-spaces-cancel".into())
                            .p(px(6.))
                            .cursor_pointer()
                            .child(if plan.operations.is_empty() {
                                fl!("sync-spaces-close")
                            } else {
                                fl!("sync-spaces-cancel")
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.cancel_sync_spaces(window, cx);
                            })),
                    )
                    .when(!plan.operations.is_empty(), |actions| {
                        actions.child(
                            div()
                                .id("sync-spaces-submit")
                                .debug_selector(|| "sync-spaces-submit".into())
                                .p(px(6.))
                                .rounded(px(corners::CONTROL))
                                .bg(rgb(theme.active))
                                .cursor_pointer()
                                .child(fl!("sync-spaces-submit"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.confirm_sync_spaces(window, cx);
                                })),
                        )
                    }),
            )
    }

    fn render_sync_running(
        &self,
        done: usize,
        total: usize,
        host: &str,
        space: &str,
        kind: StepKind,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let fraction = if total == 0 {
            1.
        } else {
            (done as f32 / total as f32).clamp(0., 1.)
        };
        let detail = match kind {
            StepKind::Clone => fl!(
                "sync-spaces-running-cloning",
                space = space.to_owned(),
                host = host.to_owned()
            ),
            StepKind::Worktree => fl!(
                "sync-spaces-running-worktree",
                space = space.to_owned(),
                host = host.to_owned()
            ),
            StepKind::Open => fl!(
                "sync-spaces-running-opening",
                space = space.to_owned(),
                host = host.to_owned()
            ),
        };
        div()
            .debug_selector(|| "sync-spaces-running".into())
            .flex()
            .flex_col()
            .p(px(8.))
            .gap(px(12.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(fl!(
                "sync-spaces-running-title",
                done = done,
                total = total
            )))
            .child(bar(
                "sync-spaces-run-bar",
                Progress::Working(fraction),
                crate::menu::accent(theme).into(),
                rgb(theme.active).into(),
            ))
            .child(
                div()
                    .truncate()
                    .text_color(rgb(theme.subtext()))
                    .child(detail),
            )
            .child(
                div()
                    .text_color(rgb(theme.muted))
                    .child(fl!("sync-spaces-running-note")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("sync-spaces-stop")
                            .debug_selector(|| "sync-spaces-stop".into())
                            .p(px(6.))
                            .cursor_pointer()
                            .text_color(crate::menu::danger(theme))
                            .child(fl!("sync-spaces-stop"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.cancel_sync_spaces(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("sync-spaces-hide")
                            .debug_selector(|| "sync-spaces-hide".into())
                            .p(px(6.))
                            .rounded(px(corners::CONTROL))
                            .bg(rgb(theme.active))
                            .cursor_pointer()
                            .child(fl!("sync-spaces-hide"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.hide_sync_spaces(window, cx);
                            })),
                    ),
            )
    }

    fn render_sync_failed(&self, message: &str, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(|| "sync-spaces-failed".into())
            .flex()
            .flex_col()
            .p(px(8.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("sync-spaces-failed-title")),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(message.to_owned()),
            )
            .child(
                div().flex().justify_end().child(
                    div()
                        .id("sync-spaces-close")
                        .debug_selector(|| "sync-spaces-close".into())
                        .p(px(6.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(theme.active))
                        .cursor_pointer()
                        .child(fl!("sync-spaces-close"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.cancel_sync_spaces(window, cx);
                        })),
                ),
            )
    }
}

fn ready_summary(scope: &SyncScope, plan: &Plan) -> String {
    if plan.operations.is_empty() {
        return match scope {
            SyncScope::AllHosts { .. } => fl!("sync-spaces-in-sync", hosts = plan.hosts),
            SyncScope::Project {
                project_label,
                destination_host_label,
                ..
            } => fl!(
                "sync-spaces-project-in-sync",
                project = project_label.as_str(),
                destination = destination_host_label.as_deref().unwrap_or("")
            ),
        };
    }
    let mut parts = Vec::new();
    let open = plan.open_count();
    let clone = plan.clone_count();
    let wt = plan.worktree_count();
    if open > 0 {
        parts.push(fl!("sync-spaces-part-open", count = open));
    }
    if clone > 0 {
        parts.push(fl!("sync-spaces-part-clone", count = clone));
    }
    if wt > 0 {
        parts.push(fl!("sync-spaces-part-worktree", count = wt));
    }
    let joined = parts.join(", ");
    let mut chars = joined.chars();
    let summary = match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => joined,
    };
    match scope {
        SyncScope::AllHosts { .. } => {
            fl!(
                "sync-spaces-summary-parts",
                summary = summary,
                hosts = plan.hosts
            )
        }
        SyncScope::Project {
            destination_host_label,
            ..
        } => fl!(
            "sync-spaces-project-summary-parts",
            summary = summary,
            destination = destination_host_label.as_deref().unwrap_or("")
        ),
    }
}
