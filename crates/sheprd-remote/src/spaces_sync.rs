//! Sync folders (spaces) and optionally linked Git worktrees across connected
//! hosts, either as a union across all hosts or for a single repository from
//! one host to another.
//!
//! Planning inspects each participating host's open spaces in a single batched
//! script, forms their deduplicated set (matching Git repositories by remote
//! identity, linked worktrees by `(repo, branch|head)`, and plain folders by
//! `$HOME`-relative path), and probes each destination host for anything not
//! yet open:
//!
//! - An existing matching folder, checkout, or worktree is planned as
//!   [`Action::OpenExisting`].
//! - A missing Git repository is planned as [`Action::Clone`] into the same
//!   `$HOME`-relative path (cloning from `origin` or falling back to a Git
//!   bundle from the source host).
//! - A missing linked Git worktree (when enabled) is planned as
//!   [`Action::CreateWorktree`] (fetching the branch from `origin` or
//!   transferring a commit bundle from the source host for unpushed commits).
//! - A missing non-Git folder or an occupied path is recorded in
//!   [`Plan::skipped`] and left alone.
//!
//! Every function runs host scripts and blocks: call them on a background
//! thread, never the UI thread.

mod error;
mod plan;
mod probe;
#[cfg(test)]
mod tests;
mod worktree;

pub use error::{Error, Result};

use crate::teleport::{Host, provision};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};

/// Maximum connected hosts inspected in a single sync pass.
pub const MAX_HOSTS: usize = 32;
/// Maximum open spaces inspected per host.
pub const MAX_SPACES_PER_HOST: usize = 256;

/// Options controlling what a multi-host sync includes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncOptions {
    /// Also sync linked Git worktrees across hosts.
    pub include_worktrees: bool,
}

/// One connected host and the spaces currently open on it.
#[derive(Debug, Clone)]
pub struct HostInput {
    pub endpoint_id: String,
    pub label: String,
    pub host: Host,
    pub spaces: Vec<OpenSpace>,
}

/// One open space reported by a host (main checkout, plain folder, or linked
/// worktree when worktree sync is enabled).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSpace {
    pub label: String,
    pub custom: bool,
    pub cwd: String,
}

/// What a sync will do across the participating hosts.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Connected hosts inspected successfully.
    pub hosts: usize,
    /// Distinct spaces (including linked worktrees when enabled) found.
    pub spaces: usize,
    pub operations: Vec<PlannedOp>,
    pub skipped: Vec<SkippedOp>,
    pub errors: Vec<HostError>,
}

impl Plan {
    /// Operations that open an already-existing folder, checkout, or worktree.
    pub fn open_count(&self) -> usize {
        self.operations
            .iter()
            .filter(|op| matches!(op.action, Action::OpenExisting))
            .count()
    }

    /// Operations that clone a missing Git repository before opening it.
    pub fn clone_count(&self) -> usize {
        self.operations
            .iter()
            .filter(|op| matches!(op.action, Action::Clone { .. }))
            .count()
    }

    /// Operations that create a linked Git worktree before opening it.
    pub fn worktree_count(&self) -> usize {
        self.operations
            .iter()
            .filter(|op| matches!(op.action, Action::CreateWorktree { .. }))
            .count()
    }

    /// Planned linked worktrees whose source checkout has uncommitted changes.
    pub fn dirty_worktree_count(&self) -> usize {
        self.operations
            .iter()
            .filter(|op| {
                matches!(
                    op.action,
                    Action::CreateWorktree {
                        dirty_on_source: true,
                        ..
                    }
                )
            })
            .count()
    }
}

/// One space or worktree to open (and optionally clone or create first) on one
/// destination host.
#[derive(Debug, Clone)]
pub struct PlannedOp {
    pub endpoint_id: String,
    pub host_label: String,
    pub space_label: String,
    /// Parent repository label when this operation is a linked worktree.
    pub repo_label: Option<String>,
    pub custom: bool,
    /// Resolved path on the destination host (for [`Action::CreateWorktree`],
    /// this holds the destination repository path until materialized).
    pub path: String,
    pub action: Action,
}

/// How [`PlannedOp`] puts the space on its destination host.
#[derive(Debug, Clone)]
pub enum Action {
    /// Folder, checkout, or worktree already exists at `path`.
    OpenExisting,
    /// Clone the Git repository from `origin` (or bundle from `source_host`).
    Clone {
        source_host: Host,
        source_key: String,
        origin: Option<String>,
    },
    /// Create a linked Git worktree in `repo_path` for `branch` / `head`,
    /// fetching from `origin` or transferring a commit bundle from `source_host`.
    CreateWorktree {
        source_host: Host,
        source_key: String,
        repo_path: String,
        repo_name: String,
        branch: Option<String>,
        head: String,
        origin: Option<String>,
        dirty_on_source: bool,
    },
}

/// A missing space left alone on a destination host, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedOp {
    pub endpoint_id: String,
    pub host_label: String,
    pub space_label: String,
    pub path: String,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Non-Git folder does not exist on the destination host.
    MissingFolder,
    /// Another repository or a non-directory already sits at that path.
    Occupied,
}

/// A host that could not be inspected or probed during planning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostError {
    pub endpoint_id: String,
    pub host_label: String,
    pub message: String,
}

/// Inspect all `hosts`, compute the union of their top-level spaces, and probe
/// each host for the spaces it is missing.
pub fn plan(hosts: &[HostInput], cancelled: &AtomicBool) -> Result<Plan> {
    plan_with_options(hosts, SyncOptions::default(), cancelled)
}

/// Inspect all `hosts`, compute the union of their spaces (and optionally
/// linked Git worktrees), and probe each host for what it is missing.
pub fn plan_with_options(
    hosts: &[HostInput],
    options: SyncOptions,
    cancelled: &AtomicBool,
) -> Result<Plan> {
    if hosts.len() < 2 {
        return Err(Error::TooFewHosts);
    }
    let hosts = &hosts[..hosts.len().min(MAX_HOSTS)];

    let inspected_results: Vec<Result<probe::InspectedHost>> = std::thread::scope(|scope| {
        let handles: Vec<_> = hosts
            .iter()
            .map(|input| {
                scope
                    .spawn(move || probe::inspect_host(input, options.include_worktrees, cancelled))
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or(Err(Error::Cancelled)))
            .collect()
    });
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }

    let mut inspected = Vec::new();
    let mut errors = Vec::new();
    for (input, result) in hosts.iter().zip(inspected_results) {
        match result {
            Ok(host) => inspected.push(host),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) => errors.push(HostError {
                endpoint_id: input.endpoint_id.clone(),
                host_label: input.label.clone(),
                message: error.to_string(),
            }),
        }
    }

    if inspected.len() < 2 {
        return Ok(Plan {
            hosts: inspected.len(),
            spaces: 0,
            operations: Vec::new(),
            skipped: Vec::new(),
            errors,
        });
    }

    let union = plan::build_union(&inspected);
    let per_host_jobs: Vec<Vec<plan::ProbeJob>> = inspected
        .iter()
        .map(|host| plan::probe_jobs_for_host(host, &union))
        .collect();

    let probe_results: Vec<Result<Vec<probe::ProbeState>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = inspected
            .iter()
            .zip(&per_host_jobs)
            .map(|(host, jobs)| {
                let targets: Vec<_> = jobs.iter().map(|job| job.target().clone()).collect();
                scope.spawn(move || probe::probe_host(&host.host, &targets, cancelled))
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or(Err(Error::Cancelled)))
            .collect()
    });
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }

    let mut operations = Vec::new();
    let mut skipped = Vec::new();
    for ((host, jobs), result) in inspected.iter().zip(&per_host_jobs).zip(probe_results) {
        match result {
            Ok(probes) => {
                let (ops, skips) = plan::classify_probes(host, &union, jobs, &probes);
                operations.extend(ops);
                skipped.extend(skips);
            }
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) => errors.push(HostError {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                message: error.to_string(),
            }),
        }
    }

    Ok(Plan {
        hosts: inspected.len(),
        spaces: union.spaces.len() + union.worktrees.len(),
        operations,
        skipped,
        errors,
    })
}

/// Plan syncing one repository (`project_cwd`, either its main checkout or any
/// of its linked worktrees) and all of its open linked worktrees from `source`
/// onto `destination`.
pub fn plan_project(
    source: &HostInput,
    destination: &HostInput,
    project_cwd: &str,
    cancelled: &AtomicBool,
) -> Result<Plan> {
    let (source_res, dest_res) = std::thread::scope(|scope| {
        let s = scope.spawn(|| probe::inspect_host(source, true, cancelled));
        let d = scope.spawn(|| probe::inspect_host(destination, true, cancelled));
        (
            s.join().unwrap_or(Err(Error::Cancelled)),
            d.join().unwrap_or(Err(Error::Cancelled)),
        )
    });
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let inspected_source = source_res?;
    let inspected_dest = dest_res?;
    let Some(union) = plan::build_project_union(&inspected_source, project_cwd) else {
        return Err(Error::ProjectNotFound);
    };
    let jobs = plan::probe_jobs_for_host(&inspected_dest, &union);
    let targets: Vec<_> = jobs.iter().map(|job| job.target().clone()).collect();
    let probes = probe::probe_host(&inspected_dest.host, &targets, cancelled)?;
    let (operations, skipped) = plan::classify_probes(&inspected_dest, &union, &jobs, &probes);
    Ok(Plan {
        hosts: 2,
        spaces: union.spaces.len() + union.worktrees.len(),
        operations,
        skipped,
        errors: Vec::new(),
    })
}

/// Materialize one [`PlannedOp`] on `destination` (cloning a missing repo or
/// creating a linked worktree) and return the final directory path on
/// `destination` ready to open as a workspace.
pub fn materialize_operation(
    op: &PlannedOp,
    destination: &Host,
    cancelled: &AtomicBool,
) -> Result<String> {
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    match &op.action {
        Action::OpenExisting => Ok(op.path.clone()),
        Action::Clone {
            source_host,
            source_key,
            origin,
        } => {
            provision::clone(
                source_host,
                source_key,
                destination,
                &op.path,
                origin.as_deref(),
                cancelled,
            )
            .map_err(|error| match error {
                crate::teleport::Error::Cancelled => Error::Cancelled,
                other => Error::Teleport(other),
            })?;
            Ok(op.path.clone())
        }
        Action::CreateWorktree {
            source_host,
            source_key,
            repo_path,
            repo_name,
            branch,
            head,
            origin,
            ..
        } => worktree::create_worktree(
            &worktree::WorktreeSpec {
                source_host,
                source_key,
                destination,
                repo_path,
                repo_name,
                branch: branch.as_deref(),
                head,
                origin: origin.as_deref(),
            },
            cancelled,
        ),
    }
}

/// Clone a [`PlannedOp`] whose action is [`Action::Clone`] onto `destination`.
/// Retained for callers that only clone top-level spaces.
pub fn clone_operation(op: &PlannedOp, destination: &Host, cancelled: &AtomicBool) -> Result<()> {
    materialize_operation(op, destination, cancelled).map(drop)
}

/// Helper map of endpoint IDs to [`Host`] for executing a [`Plan`].
pub fn host_map(hosts: &[HostInput]) -> HashMap<String, Host> {
    hosts
        .iter()
        .map(|input| (input.endpoint_id.clone(), input.host.clone()))
        .collect()
}
