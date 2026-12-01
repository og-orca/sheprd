//! Syncing spaces (folders) and optionally linked Git worktrees across
//! connected hosts — either as a union across all connected hosts (with an
//! "Include linked worktrees" toggle) or for one chosen repository and all of
//! its open linked worktrees from one host to another.
//!
//! Planning runs on a background thread (`sheprd_remote::spaces_sync`) and
//! shows what will be opened, cloned, or created as linked worktrees.
//! Confirming materializes any clones/worktrees off the UI thread and opens
//! each resulting workspace on its destination host (Herdr 1 via
//! `workspace.create`, or Herdr 2 as a kept workspace). Existing spaces and
//! worktrees on every host are left untouched.

// i18n: migrated
mod render;
#[cfg(test)]
mod tests;

use crate::{
    SheprdWindow,
    browser::{Store, scope},
    core_terminals::{Host as CoreHost, Purpose},
    i18n::{Localize, fl},
    menu::Page,
    window::Flash,
};
use gpui::{Context, KeyDownEvent, Window};
use serde_json::json;
use sheprd_backend::Spawn;
use sheprd_client::Method;
use sheprd_remote::{
    spaces_sync::{self, Action, HostInput, OpenSpace, Plan, PlannedOp, SyncOptions},
    teleport::Host,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

/// What a running step is doing, for the progress caption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StepKind {
    Open,
    Clone,
    Worktree,
}

impl StepKind {
    fn of(action: &Action) -> Self {
        match action {
            Action::OpenExisting => Self::Open,
            Action::Clone { .. } => Self::Clone,
            Action::CreateWorktree { .. } => Self::Worktree,
        }
    }
}

/// Whether this sync covers all connected hosts or one repository from a source
/// host to a chosen destination host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SyncScope {
    AllHosts {
        include_worktrees: bool,
    },
    Project {
        source_endpoint_id: String,
        source_host_label: String,
        project_label: String,
        project_cwd: String,
        destination_endpoint_id: Option<String>,
        destination_host_label: Option<String>,
    },
}

/// Background events sent from the planning or execution thread to the window.
enum Event {
    Planned(spaces_sync::Result<Plan>),
    Progress {
        done: usize,
        total: usize,
        host: String,
        space: String,
        kind: StepKind,
    },
    ReadyToOpen {
        op: PlannedOp,
        path: String,
    },
    OpFailed {
        host: String,
        space: String,
        error: String,
    },
    Finished {
        cancelled: bool,
    },
}

/// Current stage of a space sync in this window.
pub(crate) enum Stage {
    /// Picking a destination host for a single-project sync.
    ChoosingHost {
        candidates: Vec<(String, String)>,
        selected: usize,
    },
    Scanning {
        hosts: usize,
    },
    Ready(Plan),
    Running {
        done: usize,
        total: usize,
        current_host: String,
        current_space: String,
        kind: StepKind,
        opened: usize,
        failed: usize,
    },
    Failed(String),
}

/// Active space-sync job and its worker channel.
pub(crate) struct SpacesSync {
    pub(super) scope: SyncScope,
    pub(super) stage: Stage,
    hosts: HashMap<String, Host>,
    cancelled: Arc<AtomicBool>,
    events: mpsc::Receiver<Event>,
}

impl SpacesSync {
    /// Whether background work (scanning or materializing) is still running.
    pub(crate) fn active(&self) -> bool {
        matches!(self.stage, Stage::Scanning { .. } | Stage::Running { .. })
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

fn spawn_worker(
    work: impl FnOnce(&mpsc::Sender<Event>, &AtomicBool) + Send + 'static,
) -> (Arc<AtomicBool>, mpsc::Receiver<Event>) {
    let (sender, receiver) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let spawned = std::thread::Builder::new()
        .name("sheprd-sync-spaces".into())
        .spawn(move || work(&sender, &flag));
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start the space sync worker");
    }
    (cancelled, receiver)
}

impl SheprdWindow {
    /// Connected, scriptable hosts participating in a space sync, along with
    /// each host's currently open top-level spaces.
    pub(crate) fn sync_space_hosts(&self) -> Vec<HostInput> {
        self.sync_space_hosts_with(false)
    }

    /// Connected, scriptable hosts participating in a space sync, optionally
    /// including linked Git worktrees.
    pub(crate) fn sync_space_hosts_with(&self, include_worktrees: bool) -> Vec<HostInput> {
        let mut hosts = Vec::new();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if !endpoint.enabled {
                continue;
            }
            let live = self.live_at(index);
            let herdr_1 = live.status.is_connected()
                && live.snapshot.is_some()
                && endpoint.connection.handle.is_some();
            let ep_scope = scope(endpoint);
            let core_host = CoreHost::of(&ep_scope);
            let core_connected = self.core_terminals.is_connected(&core_host)
                || (self.core_host() == Some(index) && self.new_workspaces_use_core_on(index));
            if !herdr_1 && !core_connected {
                continue;
            }
            let Ok(host) = sheprd_remote::work::host_for_kept(&endpoint.connection.target) else {
                continue;
            };
            let mut spaces = Vec::new();
            if herdr_1 && let Some(snapshot) = live.snapshot.as_ref() {
                for workspace in &snapshot.workspaces {
                    let linked = workspace
                        .worktree
                        .as_ref()
                        .is_some_and(|tree| tree.is_linked_worktree);
                    if linked && !include_worktrees {
                        continue;
                    }
                    // For a main checkout whose shell wandered, prefer the repo
                    // root; for a linked worktree, keep its own checkout path.
                    let cwd = if linked {
                        workspace.new_workspace_cwd.clone()
                    } else {
                        workspace
                            .worktree
                            .as_ref()
                            .and_then(|tree| crate::worktree::checkout_root(&tree.key))
                            .map(str::to_owned)
                            .unwrap_or_else(|| workspace.new_workspace_cwd.clone())
                    };
                    if cwd.is_empty() {
                        continue;
                    }
                    spaces.push(OpenSpace {
                        label: workspace.label.clone(),
                        custom: workspace.custom_label,
                        cwd,
                    });
                }
            }
            if let Some(core) = self.sessions(index).core.as_ref() {
                for workspace in &core.workspaces {
                    let linked = workspace.worktree.as_ref().is_some_and(|tree| tree.linked);
                    if linked && !include_worktrees {
                        continue;
                    }
                    if workspace.cwd.is_empty() {
                        continue;
                    }
                    spaces.push(OpenSpace {
                        label: workspace.label.clone(),
                        custom: workspace.custom_label,
                        cwd: workspace.cwd.clone(),
                    });
                }
            }
            hosts.push(HostInput {
                endpoint_id: endpoint.id.clone(),
                label: endpoint.label.clone(),
                host,
                spaces,
            });
        }
        hosts
    }

    /// Connected hosts other than `source_endpoint_id` eligible to receive a
    /// synced project.
    pub(crate) fn other_sync_hosts(&self, source_endpoint_id: &str) -> Vec<(String, String)> {
        self.sync_space_hosts_with(false)
            .into_iter()
            .filter(|host| host.endpoint_id != source_endpoint_id)
            .map(|host| (host.endpoint_id, host.label))
            .collect()
    }

    /// Opens the Sync Spaces dialog across all connected hosts (top-level
    /// spaces by default, with an in-dialog toggle for linked worktrees).
    pub(crate) fn open_sync_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.open_sync_spaces_with(false, window, cx)
    }

    /// Opens the Sync Spaces dialog across all connected hosts, with
    /// `include_worktrees` pre-selected.
    pub(crate) fn open_sync_spaces_with(
        &mut self,
        include_worktrees: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.spaces_sync.as_ref().is_some_and(SpacesSync::active) {
            if !self.open_menu(window, cx) {
                return false;
            }
            self.menu.page = Some(Page::SyncSpaces);
            cx.notify();
            return true;
        }
        let inputs = self.sync_space_hosts_with(include_worktrees);
        if inputs.len() < 2 {
            self.show_flash(Flash::warning(fl!("sync-spaces-need-hosts")), cx);
            return false;
        }
        if !self.open_menu(window, cx) {
            return false;
        }
        self.start_all_hosts_scan(inputs, include_worktrees);
        self.menu.page = Some(Page::SyncSpaces);
        cx.notify();
        true
    }

    fn start_all_hosts_scan(&mut self, inputs: Vec<HostInput>, include_worktrees: bool) {
        if let Some(previous) = self.spaces_sync.as_ref() {
            previous.cancel();
        }
        let count = inputs.len();
        let hosts = spaces_sync::host_map(&inputs);
        let options = SyncOptions { include_worktrees };
        let (cancelled, events) = spawn_worker(move |sender, cancelled| {
            let result = spaces_sync::plan_with_options(&inputs, options, cancelled);
            let _ = sender.send(Event::Planned(result));
        });
        self.spaces_sync = Some(SpacesSync {
            scope: SyncScope::AllHosts { include_worktrees },
            stage: Stage::Scanning { hosts: count },
            hosts,
            cancelled,
            events,
        });
    }

    /// Toggles "Include linked worktrees" in the all-hosts dialog and re-scans.
    pub(super) fn toggle_sync_worktrees(&mut self, cx: &mut Context<Self>) {
        let Some(sync) = self.spaces_sync.as_ref() else {
            return;
        };
        let SyncScope::AllHosts { include_worktrees } = sync.scope else {
            return;
        };
        if matches!(sync.stage, Stage::Running { .. }) {
            return;
        }
        let next = !include_worktrees;
        let inputs = self.sync_space_hosts_with(next);
        if inputs.len() < 2 {
            self.show_flash(Flash::warning(fl!("sync-spaces-need-hosts")), cx);
            return;
        }
        self.start_all_hosts_scan(inputs, next);
        cx.notify();
    }

    /// Opens the single-project sync flow for `project_cwd` on
    /// `source_endpoint_id`, targeting `destination_endpoint_id` when given or
    /// prompting for a destination host when multiple other hosts are connected.
    pub(crate) fn open_sync_project(
        &mut self,
        source_endpoint_id: &str,
        project_label: String,
        project_cwd: String,
        destination_endpoint_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.spaces_sync.as_ref().is_some_and(SpacesSync::active) {
            if !self.open_menu(window, cx) {
                return false;
            }
            self.menu.page = Some(Page::SyncSpaces);
            cx.notify();
            return true;
        }
        let inputs = self.sync_space_hosts_with(true);
        let Some(source) = inputs
            .iter()
            .find(|host| host.endpoint_id == source_endpoint_id)
            .cloned()
        else {
            self.show_flash(Flash::warning(fl!("sync-spaces-need-other-host")), cx);
            return false;
        };
        let candidates: Vec<(String, String)> = inputs
            .iter()
            .filter(|host| host.endpoint_id != source_endpoint_id)
            .map(|host| (host.endpoint_id.clone(), host.label.clone()))
            .collect();
        if candidates.is_empty() {
            self.show_flash(Flash::warning(fl!("sync-spaces-need-other-host")), cx);
            return false;
        }
        let chosen = if let Some(dest_id) = destination_endpoint_id {
            candidates.iter().find(|(id, _)| id == dest_id).cloned()
        } else if candidates.len() == 1 {
            Some(candidates[0].clone())
        } else {
            None
        };
        if !self.open_menu(window, cx) {
            return false;
        }
        if let Some((dest_id, dest_label)) = chosen {
            let Some(dest) = inputs
                .iter()
                .find(|host| host.endpoint_id == dest_id)
                .cloned()
            else {
                return false;
            };
            self.start_project_scan(source, dest, project_label, project_cwd, dest_label);
        } else {
            let (_, events) = mpsc::channel();
            self.spaces_sync = Some(SpacesSync {
                scope: SyncScope::Project {
                    source_endpoint_id: source.endpoint_id,
                    source_host_label: source.label,
                    project_label,
                    project_cwd,
                    destination_endpoint_id: None,
                    destination_host_label: None,
                },
                stage: Stage::ChoosingHost {
                    candidates,
                    selected: 0,
                },
                hosts: spaces_sync::host_map(&inputs),
                cancelled: Arc::new(AtomicBool::new(false)),
                events,
            });
        }
        self.menu.page = Some(Page::SyncSpaces);
        cx.notify();
        true
    }

    pub(super) fn choose_sync_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(sync) = self.spaces_sync.as_ref() else {
            return;
        };
        let Stage::ChoosingHost { candidates, .. } = &sync.stage else {
            return;
        };
        let Some((dest_id, dest_label)) = candidates.get(index).cloned() else {
            return;
        };
        let SyncScope::Project {
            source_endpoint_id,
            project_label,
            project_cwd,
            ..
        } = sync.scope.clone()
        else {
            return;
        };
        let inputs = self.sync_space_hosts_with(true);
        let (Some(source), Some(dest)) = (
            inputs
                .iter()
                .find(|host| host.endpoint_id == source_endpoint_id)
                .cloned(),
            inputs
                .iter()
                .find(|host| host.endpoint_id == dest_id)
                .cloned(),
        ) else {
            self.show_flash(Flash::warning(fl!("sync-spaces-need-other-host")), cx);
            return;
        };
        self.start_project_scan(source, dest, project_label, project_cwd, dest_label);
        cx.notify();
    }

    fn start_project_scan(
        &mut self,
        source: HostInput,
        dest: HostInput,
        project_label: String,
        project_cwd: String,
        dest_label: String,
    ) {
        if let Some(previous) = self.spaces_sync.as_ref() {
            previous.cancel();
        }
        let hosts = spaces_sync::host_map(&[source.clone(), dest.clone()]);
        let scope = SyncScope::Project {
            source_endpoint_id: source.endpoint_id.clone(),
            source_host_label: source.label.clone(),
            project_label,
            project_cwd: project_cwd.clone(),
            destination_endpoint_id: Some(dest.endpoint_id.clone()),
            destination_host_label: Some(dest_label),
        };
        let (cancelled, events) = spawn_worker(move |sender, cancelled| {
            let result = spaces_sync::plan_project(&source, &dest, &project_cwd, cancelled);
            let _ = sender.send(Event::Planned(result));
        });
        self.spaces_sync = Some(SpacesSync {
            scope,
            stage: Stage::Scanning { hosts: 2 },
            hosts,
            cancelled,
            events,
        });
    }

    /// Confirms the planned sync: runs any needed clones and worktree creations
    /// in the background and opens every synced workspace on its target host.
    pub(super) fn confirm_sync_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sync) = self.spaces_sync.take() else {
            return;
        };
        let Stage::Ready(plan) = sync.stage else {
            self.spaces_sync = Some(sync);
            return;
        };
        if plan.operations.is_empty() {
            if self.menu.page == Some(Page::SyncSpaces) {
                self.dismiss_menu(window, cx);
            }
            cx.notify();
            return;
        }
        let total = plan.operations.len();
        let first = &plan.operations[0];
        let initial_stage = Stage::Running {
            done: 0,
            total,
            current_host: first.host_label.clone(),
            current_space: first.space_label.clone(),
            kind: StepKind::of(&first.action),
            opened: 0,
            failed: 0,
        };
        let scope = sync.scope;
        let hosts = sync.hosts;
        let worker_hosts = hosts.clone();
        let operations = plan.operations;
        let (cancelled, events) = spawn_worker(move |sender, cancelled| {
            for (done, op) in operations.into_iter().enumerate() {
                if cancelled.load(Ordering::Acquire) {
                    let _ = sender.send(Event::Finished { cancelled: true });
                    return;
                }
                let kind = StepKind::of(&op.action);
                let _ = sender.send(Event::Progress {
                    done,
                    total,
                    host: op.host_label.clone(),
                    space: op.space_label.clone(),
                    kind,
                });
                if matches!(op.action, Action::OpenExisting) {
                    let path = op.path.clone();
                    let _ = sender.send(Event::ReadyToOpen { op, path });
                    continue;
                }
                let Some(destination) = worker_hosts.get(&op.endpoint_id) else {
                    let _ = sender.send(Event::OpFailed {
                        host: op.host_label,
                        space: op.space_label,
                        error: "host unavailable".into(),
                    });
                    continue;
                };
                match spaces_sync::materialize_operation(&op, destination, cancelled) {
                    Ok(path) => {
                        let _ = sender.send(Event::ReadyToOpen { op, path });
                    }
                    Err(spaces_sync::Error::Cancelled) => {
                        let _ = sender.send(Event::Finished { cancelled: true });
                        return;
                    }
                    Err(error) => {
                        let _ = sender.send(Event::OpFailed {
                            host: op.host_label,
                            space: op.space_label,
                            error: error.to_string(),
                        });
                    }
                }
            }
            let _ = sender.send(Event::Finished { cancelled: false });
        });
        self.spaces_sync = Some(SpacesSync {
            scope,
            stage: initial_stage,
            hosts,
            cancelled,
            events,
        });
        cx.notify();
    }

    /// Cancels an active scan/sync or closes a finished dialog.
    pub(super) fn cancel_sync_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sync) = self.spaces_sync.as_ref() {
            sync.cancel();
            if !matches!(sync.stage, Stage::Running { .. }) {
                self.spaces_sync = None;
            }
        }
        if self.menu.page == Some(Page::SyncSpaces) {
            self.dismiss_menu(window, cx);
        }
        cx.notify();
    }

    /// Dismisses the dialog without cancelling a running sync.
    pub(super) fn hide_sync_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sync) = self.spaces_sync.as_ref()
            && !matches!(sync.stage, Stage::Running { .. })
        {
            sync.cancel();
            self.spaces_sync = None;
        }
        if self.menu.page == Some(Page::SyncSpaces) {
            self.dismiss_menu(window, cx);
        }
        cx.notify();
    }

    /// Drains background worker events into the window on each poll tick.
    pub(crate) fn poll_spaces_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut received = Vec::new();
        if let Some(sync) = self.spaces_sync.as_ref() {
            while let Ok(event) = sync.events.try_recv() {
                received.push(event);
            }
        }
        if received.is_empty() {
            return;
        }
        let mut changed = false;
        for event in received {
            match event {
                Event::Planned(Ok(plan)) => {
                    if let Some(sync) = self.spaces_sync.as_mut() {
                        sync.stage = Stage::Ready(plan);
                        changed = true;
                    }
                }
                Event::Planned(Err(spaces_sync::Error::Cancelled)) => {
                    self.spaces_sync = None;
                    if self.menu.page == Some(Page::SyncSpaces) {
                        self.dismiss_menu(window, cx);
                    }
                    changed = true;
                }
                Event::Planned(Err(error)) => {
                    if let Some(sync) = self.spaces_sync.as_mut() {
                        sync.stage = Stage::Failed(error.localize());
                        changed = true;
                    }
                }
                Event::Progress {
                    done,
                    total,
                    host,
                    space,
                    kind,
                } => {
                    if let Some(sync) = self.spaces_sync.as_mut()
                        && let Stage::Running {
                            done: current_done,
                            total: current_total,
                            current_host,
                            current_space,
                            kind: current_kind,
                            ..
                        } = &mut sync.stage
                    {
                        *current_done = done;
                        *current_total = total;
                        *current_host = host;
                        *current_space = space;
                        *current_kind = kind;
                        changed = true;
                    }
                }
                Event::ReadyToOpen { op, path } => {
                    let ok = self.open_synced_space(&op, &path, cx);
                    if let Some(sync) = self.spaces_sync.as_mut()
                        && let Stage::Running { opened, failed, .. } = &mut sync.stage
                    {
                        if ok {
                            *opened += 1;
                        } else {
                            *failed += 1;
                        }
                        changed = true;
                    }
                }
                Event::OpFailed { host, space, error } => {
                    tracing::warn!(%host, %space, %error, "space sync operation failed");
                    if let Some(sync) = self.spaces_sync.as_mut()
                        && let Stage::Running { failed, .. } = &mut sync.stage
                    {
                        *failed += 1;
                        changed = true;
                    }
                }
                Event::Finished { cancelled } => {
                    let summary = self.spaces_sync.take().and_then(|sync| match sync.stage {
                        Stage::Running { opened, failed, .. } => Some((opened, failed)),
                        _ => None,
                    });
                    if self.menu.page == Some(Page::SyncSpaces) {
                        self.dismiss_menu(window, cx);
                    }
                    if let Some((opened, failed)) = summary {
                        let flash = if cancelled {
                            Flash::warning(fl!("sync-spaces-cancelled", opened = opened))
                        } else if failed == 0 {
                            Flash::success(fl!("sync-spaces-done", opened = opened))
                        } else {
                            Flash::warning(fl!(
                                "sync-spaces-partial",
                                opened = opened,
                                failed = failed
                            ))
                        };
                        self.show_flash(flash, cx);
                    }
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// Opens one synced folder or worktree on its destination host (Herdr 1 or
    /// Herdr 2) without stealing focus from the user's current workspace.
    fn open_synced_space(&mut self, op: &PlannedOp, path: &str, cx: &mut Context<Self>) -> bool {
        let Some(index) = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == op.endpoint_id && endpoint.enabled)
        else {
            return false;
        };
        let target_path = Path::new(path);
        if self.space_already_open_on(index, target_path, cx) {
            return true;
        }
        if self.new_workspaces_use_core_on(index) {
            let ep_scope = scope(&self.endpoints[index]);
            let label = op.custom.then_some(op.space_label.as_str());
            let Some(id) = self.keep_workspace_in(&ep_scope, label, Some(target_path), cx) else {
                return false;
            };
            let spawn = Spawn {
                cwd: Some(PathBuf::from(path)),
                ..Spawn::default()
            };
            self.start_core_program(
                Purpose::Tab {
                    focus: false,
                    group: None,
                    scope: ep_scope,
                    workspace: id,
                },
                spawn,
                cx,
            );
            return true;
        }
        let Some(boot) = self
            .live_at(index)
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.boot_id.clone())
        else {
            return false;
        };
        let Some(handle) = self.endpoints[index].connection.handle.as_ref() else {
            return false;
        };
        let mut params = json!({
            "cwd": path,
            "focus": false,
            "trust_repository": false,
        });
        if op.custom {
            params["label"] = op.space_label.clone().into();
        }
        match handle.request(&boot, Method::WorkspaceCreate, params) {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(host = %op.host_label, %path, %error, "space sync workspace.create failed");
                false
            }
        }
    }

    fn space_already_open_on(&self, index: usize, path: &Path, cx: &gpui::App) -> bool {
        let live = self.live_at(index);
        if let Some(snapshot) = live.snapshot.as_ref()
            && snapshot.workspaces.iter().any(|workspace| {
                !workspace.new_workspace_cwd.is_empty()
                    && Path::new(&workspace.new_workspace_cwd) == path
            })
        {
            return true;
        }
        let ep_scope = scope(&self.endpoints[index]);
        cx.try_global::<Store>().is_some_and(|store| {
            store
                .kept_workspaces(&ep_scope)
                .any(|workspace| !workspace.cwd.is_empty() && Path::new(&workspace.cwd) == path)
        })
    }

    pub(crate) fn sync_spaces_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "up" | "down" => {
                if let Some(sync) = self.spaces_sync.as_mut()
                    && let Stage::ChoosingHost {
                        candidates,
                        selected,
                    } = &mut sync.stage
                    && !candidates.is_empty()
                {
                    let len = candidates.len();
                    *selected = if event.keystroke.key == "up" {
                        selected.checked_sub(1).unwrap_or(len - 1)
                    } else {
                        (*selected + 1) % len
                    };
                    cx.notify();
                }
            }
            "enter" if event.is_held => {}
            "enter" => {
                let chosen = self
                    .spaces_sync
                    .as_ref()
                    .and_then(|sync| match &sync.stage {
                        Stage::ChoosingHost { selected, .. } => Some(*selected),
                        _ => None,
                    });
                if let Some(index) = chosen {
                    self.choose_sync_host(index, cx);
                } else if let Some(sync) = self.spaces_sync.as_ref() {
                    match &sync.stage {
                        Stage::Ready(plan) if !plan.operations.is_empty() => {
                            self.confirm_sync_spaces(window, cx);
                        }
                        Stage::Ready(_) | Stage::Failed(_) => {
                            self.cancel_sync_spaces(window, cx);
                        }
                        Stage::ChoosingHost { .. }
                        | Stage::Scanning { .. }
                        | Stage::Running { .. } => {}
                    }
                }
            }
            "escape" => self.hide_sync_spaces(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }
}
