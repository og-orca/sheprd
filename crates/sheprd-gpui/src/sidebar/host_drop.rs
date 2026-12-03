//! Dragging local files onto the Spaces sidebar turns each remote host into a
//! large drop card with its open worktrees inside (D2), then streams uploads in
//! the background with inline progress on the target host or worktree row.
// i18n: migrated

mod render;
#[cfg(test)]
mod tests;

use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    window::{Flash, file_drop::quote_paths},
};
use gpui::{ClipboardItem, Context, Window};
use sheprd_client::{ConnectTarget, DeliveryDestination};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// Maximum open worktree pills shown inside a single host drop card so other
/// remote hosts remain reachable without scrolling during a drag.
pub(super) const MAX_WORKTREE_PILLS: usize = 3;

/// Width of the pop-out D2 drop drawer when dragging over a collapsed rail.
pub(super) const RAIL_DROP_DRAWER_WIDTH: f32 = 264.;

/// Identifies the sidebar row displaying inline upload progress or actions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum DropRowKey {
    Host(String),
    Workspace {
        endpoint_id: String,
        workspace_id: String,
    },
}

/// Concrete remote target chosen when dropping files onto the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HostDropTarget {
    Host {
        endpoint_id: String,
    },
    Workspace {
        endpoint_id: String,
        workspace_id: String,
        path: String,
    },
}

impl HostDropTarget {
    fn endpoint_id(&self) -> &str {
        match self {
            Self::Host { endpoint_id } | Self::Workspace { endpoint_id, .. } => endpoint_id,
        }
    }

    fn row_key(&self) -> DropRowKey {
        match self {
            Self::Host { endpoint_id } => DropRowKey::Host(endpoint_id.clone()),
            Self::Workspace {
                endpoint_id,
                workspace_id,
                ..
            } => DropRowKey::Workspace {
                endpoint_id: endpoint_id.clone(),
                workspace_id: workspace_id.clone(),
            },
        }
    }

    fn destination(&self) -> DeliveryDestination {
        match self {
            Self::Host { .. } => DeliveryDestination::Inbox,
            Self::Workspace { path, .. } => DeliveryDestination::Directory(path.clone()),
        }
    }
}

pub(super) enum DropPhase {
    Running {
        cancelled: Arc<AtomicBool>,
        sent: Arc<AtomicU64>,
        total: Arc<AtomicU64>,
        shown: (u64, u64),
    },
    Done {
        remote_paths: Vec<String>,
        copied: bool,
    },
    Failed {
        message: String,
    },
}

pub(super) struct DropJob {
    pub(super) target: HostDropTarget,
    pub(super) remaining_paths: Vec<PathBuf>,
    pub(super) delivered_paths: Vec<String>,
    pub(super) phase: DropPhase,
}

impl DropJob {
    fn cancel(&self) {
        if let DropPhase::Running { cancelled, .. } = &self.phase {
            cancelled.store(true, Ordering::Release);
        }
    }

    pub(super) fn fraction(&self) -> f32 {
        match &self.phase {
            DropPhase::Running {
                shown: (sent, total),
                ..
            } => {
                if *total == 0 {
                    0.
                } else {
                    (*sent as f64 / *total as f64).clamp(0., 1.) as f32
                }
            }
            DropPhase::Done { .. } | DropPhase::Failed { .. } => 1.,
        }
    }
}

/// Window-owned state for sidebar host drop zones and inline row uploads.
#[derive(Default)]
pub(crate) struct HostDrops {
    dragging: bool,
    jobs: HashMap<DropRowKey, DropJob>,
}

impl Drop for HostDrops {
    fn drop(&mut self) {
        for job in self.jobs.values() {
            job.cancel();
        }
    }
}

impl HostDrops {
    pub(super) fn job(&self, key: &DropRowKey) -> Option<&DropJob> {
        self.jobs.get(key)
    }

    #[cfg(test)]
    pub(super) fn any_running(&self) -> bool {
        self.jobs
            .values()
            .any(|job| matches!(job.phase, DropPhase::Running { .. }))
    }
}

impl SheprdWindow {
    /// Whether the window has at least one visible remote host (excluding Local).
    pub(super) fn has_remote_drop_hosts(&self) -> bool {
        self.displayed_devices().into_iter().any(|(_, endpoint)| {
            endpoint.id != crate::endpoint::LOCAL && self.device_visible(&endpoint.id)
        })
    }

    /// True while external files are being dragged over the Spaces sidebar (or rail)
    /// and there is at least one remote host to present as a drop target.
    pub(crate) fn showing_host_drop_zones(&self, cx: &Context<Self>) -> bool {
        self.host_drops.dragging && cx.has_active_drag() && self.has_remote_drop_hosts()
    }

    /// Whether `mouse_x` sits within the sidebar column (or the rail popout
    /// drawer while it is already open).
    pub(crate) fn sidebar_drop_contains_x(&self, window: &Window) -> bool {
        let viewport_width = f32::from(window.viewport_size().width);
        let sidebar_width = self
            .sidebar_column_width(viewport_width)
            .filter(|_| !self.hosted)
            .unwrap_or(0.);
        if sidebar_width <= 0. {
            return false;
        }
        let mouse_x = f32::from(window.mouse_position().x);
        let limit = if self.host_drops.dragging
            && self.sidebar_mode() == crate::sidebar::SidebarMode::Rail
        {
            sidebar_width + RAIL_DROP_DRAWER_WIDTH
        } else {
            sidebar_width
        };
        if crate::direction::is_rtl() {
            mouse_x >= viewport_width - limit && mouse_x <= viewport_width
        } else {
            mouse_x >= 0. && mouse_x <= limit
        }
    }

    /// Clear sidebar drop-zone mode as soon as the active OS drag ends or the
    /// pointer leaves the sidebar (and rail popout drawer, when collapsed).
    /// Entry into drop-zone mode is triggered exclusively by
    /// `.drag_over::<ExternalPaths>` on the window body, so in-app drags
    /// (tabs, sliders, workspace reorders) never activate it.
    pub(crate) fn sync_sidebar_file_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.host_drops.dragging {
            return;
        }
        let keep = cx.has_active_drag()
            && self.has_remote_drop_hosts()
            && self.sidebar_drop_contains_x(window);
        if !keep {
            self.host_drops.dragging = false;
            self.sidebar_view.update(cx, |_, cx| cx.notify());
        }
    }

    /// Record whether an active `ExternalPaths` drag is currently over the sidebar.
    pub(crate) fn note_sidebar_file_drag(&mut self, over_sidebar: bool, cx: &mut Context<Self>) {
        let active = over_sidebar && cx.has_active_drag() && self.has_remote_drop_hosts();
        if self.host_drops.dragging != active {
            self.host_drops.dragging = active;
            self.sidebar_view.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
    }

    /// Poll background host drop progress and clear drag mode once OS drag ends.
    pub(crate) fn poll_host_drops(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.host_drops.dragging && !cx.has_active_drag() {
            self.host_drops.dragging = false;
            changed = true;
        }
        for job in self.host_drops.jobs.values_mut() {
            if let DropPhase::Running {
                sent, total, shown, ..
            } = &mut job.phase
            {
                let next = (sent.load(Ordering::Relaxed), total.load(Ordering::Relaxed));
                if next != *shown {
                    *shown = next;
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// Deliver dropped local files to the specified remote host or worktree.
    pub(super) fn start_host_drop(
        &mut self,
        target: HostDropTarget,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.start_host_drop_with(
            target,
            paths,
            |connect_target, paths, destination, cancelled, progress| {
                crate::core_terminals::files::deliver(
                    connect_target,
                    paths,
                    destination,
                    cancelled,
                    progress,
                )
            },
            cx,
        );
    }

    fn start_host_drop_with(
        &mut self,
        target: HostDropTarget,
        paths: Vec<PathBuf>,
        deliver: impl FnOnce(
            &ConnectTarget,
            &[PathBuf],
            &DeliveryDestination,
            &AtomicBool,
            &mut dyn FnMut(u64, u64),
        )
            -> Result<Vec<String>, crate::core_terminals::files::DeliverFailure>
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) {
        self.start_host_drop_batch(target, paths, Vec::new(), deliver, cx);
    }

    fn start_host_drop_batch(
        &mut self,
        target: HostDropTarget,
        remaining_paths: Vec<PathBuf>,
        delivered_paths: Vec<String>,
        deliver: impl FnOnce(
            &ConnectTarget,
            &[PathBuf],
            &DeliveryDestination,
            &AtomicBool,
            &mut dyn FnMut(u64, u64),
        )
            -> Result<Vec<String>, crate::core_terminals::files::DeliverFailure>
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) {
        self.host_drops.dragging = false;
        if remaining_paths.is_empty() {
            if !delivered_paths.is_empty() {
                let key = target.row_key();
                self.host_drops.jobs.insert(
                    key,
                    DropJob {
                        target,
                        remaining_paths: Vec::new(),
                        delivered_paths: Vec::new(),
                        phase: DropPhase::Done {
                            remote_paths: delivered_paths,
                            copied: false,
                        },
                    },
                );
            }
            cx.notify();
            return;
        }
        let Some(endpoint_index) = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == target.endpoint_id())
        else {
            cx.notify();
            return;
        };
        let endpoint = &self.endpoints[endpoint_index];
        if !endpoint.enabled
            || !endpoint.live.status.is_connected()
            || !crate::core_terminals::files::can_deliver(&endpoint.connection.target)
        {
            cx.notify();
            return;
        }
        let key = target.row_key();
        if self
            .host_drops
            .jobs
            .get(&key)
            .is_some_and(|job| matches!(job.phase, DropPhase::Running { .. }))
        {
            self.show_flash(
                Flash::warning(fl!("sidebar-drop-busy", host = endpoint.label.as_str())),
                cx,
            );
            cx.notify();
            return;
        }
        let connect_target = endpoint.connection.target.clone();
        // Expanding a collapsed rail (and a collapsed host when targeting one
        // of its worktrees) keeps the inline progress and action chips visible
        // once the drag drawer closes.
        if self.sidebar_mode() == crate::sidebar::SidebarMode::Rail {
            self.toggle_sidebar();
        }
        if matches!(target, HostDropTarget::Workspace { .. })
            && self.endpoints[endpoint_index].collapsed
        {
            self.endpoints[endpoint_index].collapsed = false;
        }

        let destination = target.destination();
        let cancelled = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(0));

        let worker_target = connect_target;
        let worker_paths = remaining_paths.clone();
        let worker_dest = destination;
        let worker_cancel = cancelled.clone();
        let worker_sent = sent.clone();
        let worker_total = total.clone();
        let work = cx.background_executor().spawn(async move {
            deliver(
                &worker_target,
                &worker_paths,
                &worker_dest,
                &worker_cancel,
                &mut |bytes_sent, bytes_total| {
                    worker_total.store(bytes_total, Ordering::Relaxed);
                    worker_sent.store(bytes_sent, Ordering::Relaxed);
                },
            )
        });

        self.host_drops.jobs.insert(
            key.clone(),
            DropJob {
                target,
                remaining_paths,
                delivered_paths,
                phase: DropPhase::Running {
                    cancelled: cancelled.clone(),
                    sent,
                    total,
                    shown: (0, 0),
                },
            },
        );
        cx.notify();

        let task_cancel = cancelled;
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(job) = this.host_drops.jobs.get_mut(&key) else {
                    return;
                };
                let matches_run = matches!(
                    &job.phase,
                    DropPhase::Running { cancelled, .. } if Arc::ptr_eq(cancelled, &task_cancel)
                );
                if !matches_run {
                    return;
                }
                if task_cancel.load(Ordering::Acquire) {
                    this.host_drops.jobs.remove(&key);
                    cx.notify();
                    return;
                }
                match result {
                    Ok(mut new_paths) => {
                        job.remaining_paths.clear();
                        job.delivered_paths.append(&mut new_paths);
                        let remote_paths = std::mem::take(&mut job.delivered_paths);
                        job.phase = DropPhase::Done {
                            remote_paths,
                            copied: false,
                        };
                    }
                    Err(failure) => {
                        let done_count = failure.delivered.len().min(job.remaining_paths.len());
                        job.remaining_paths.drain(..done_count);
                        job.delivered_paths.extend(failure.delivered);
                        job.phase = DropPhase::Failed {
                            message: failure.error.localize(),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn cancel_host_drop(&mut self, key: &DropRowKey, cx: &mut Context<Self>) {
        if let Some(job) = self.host_drops.jobs.remove(key) {
            job.cancel();
            cx.notify();
        }
    }

    pub(super) fn dismiss_host_drop(&mut self, key: &DropRowKey, cx: &mut Context<Self>) {
        if self.host_drops.jobs.remove(key).is_some() {
            cx.notify();
        }
    }

    pub(super) fn retry_host_drop(&mut self, key: &DropRowKey, cx: &mut Context<Self>) {
        self.retry_host_drop_with(
            key,
            |connect_target, paths, destination, cancelled, progress| {
                crate::core_terminals::files::deliver(
                    connect_target,
                    paths,
                    destination,
                    cancelled,
                    progress,
                )
            },
            cx,
        );
    }

    fn retry_host_drop_with(
        &mut self,
        key: &DropRowKey,
        deliver: impl FnOnce(
            &ConnectTarget,
            &[PathBuf],
            &DeliveryDestination,
            &AtomicBool,
            &mut dyn FnMut(u64, u64),
        )
            -> Result<Vec<String>, crate::core_terminals::files::DeliverFailure>
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(endpoint_id) = self
            .host_drops
            .jobs
            .get(key)
            .filter(|job| matches!(job.phase, DropPhase::Failed { .. }))
            .map(|job| job.target.endpoint_id().to_owned())
        else {
            return;
        };
        let can_retry = self.endpoints.iter().any(|endpoint| {
            endpoint.id == endpoint_id
                && endpoint.enabled
                && endpoint.live.status.is_connected()
                && crate::core_terminals::files::can_deliver(&endpoint.connection.target)
        });
        if !can_retry {
            cx.notify();
            return;
        }
        let Some(job) = self.host_drops.jobs.remove(key) else {
            return;
        };
        self.start_host_drop_batch(
            job.target,
            job.remaining_paths,
            job.delivered_paths,
            deliver,
            cx,
        );
    }

    pub(super) fn copy_host_drop_path(&mut self, key: &DropRowKey, cx: &mut Context<Self>) {
        let Some(job) = self.host_drops.jobs.get_mut(key) else {
            return;
        };
        let DropPhase::Done {
            remote_paths,
            copied,
        } = &mut job.phase
        else {
            return;
        };
        let paths: Vec<PathBuf> = remote_paths.iter().map(PathBuf::from).collect();
        let text = match quote_paths(&paths) {
            Ok(quoted) => quoted,
            Err(error) => {
                self.show_flash(Flash::warning(error.localize()), cx);
                cx.notify();
                return;
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        *copied = true;
        let preview = remote_paths.first().cloned().unwrap_or_default();
        self.show_flash(
            Flash::success(fl!("sidebar-drop-path-copied", path = preview)),
            cx,
        );
        cx.notify();
    }
}
