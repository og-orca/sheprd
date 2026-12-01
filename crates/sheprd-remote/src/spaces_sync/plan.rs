//! Pure union, matching, and probe-classification logic for space sync,
//! including linked Git worktrees and single-project sync.

use super::{
    Action, PlannedOp, SkipReason, SkippedOp,
    probe::{InspectedGit, InspectedHost, InspectedSpace, ProbeState, ProbeTarget, sanitized_name},
};
use crate::teleport::{
    Host,
    remote::{MatchReason, RepoIdentity},
};

/// One deduplicated top-level space in the union across inspected hosts.
#[derive(Debug, Clone)]
pub(super) struct UnionSpace {
    pub label: String,
    pub custom: bool,
    /// Home-relative path when known; for Git repos outside `$HOME`, falls
    /// back to a sanitized folder name under `$HOME`.
    pub relative: Option<String>,
    /// Absolute path on the first host where this space was seen.
    pub source_path: String,
    pub git: Option<UnionGit>,
    /// Whether this top-level space was explicitly open on some host (false
    /// only when synthesized as a repo parent for an open linked worktree).
    pub open_somewhere: bool,
}

#[derive(Debug, Clone)]
pub(super) struct UnionGit {
    pub source_host: Host,
    pub repo_key: String,
    pub identity: RepoIdentity,
    pub origin: Option<String>,
}

/// One deduplicated linked Git worktree in the union across inspected hosts.
#[derive(Debug, Clone)]
pub(super) struct UnionWorktree {
    /// Index of the parent repository in the [`UnionSpace`] list.
    pub repo_index: usize,
    pub label: String,
    pub custom: bool,
    pub branch: Option<String>,
    pub head: String,
    pub dirty_on_source: bool,
    pub source_host: Host,
    pub source_key: String,
    pub origin: Option<String>,
}

/// All top-level spaces and linked worktrees gathered across hosts.
#[derive(Debug, Default)]
pub(super) struct Union {
    pub spaces: Vec<UnionSpace>,
    pub worktrees: Vec<UnionWorktree>,
}

/// What needs probing on one destination host.
#[derive(Debug, Clone)]
pub(super) enum ProbeJob {
    /// A top-level space not open on this host; may also have linked worktrees.
    MissingSpace {
        space_index: usize,
        target: ProbeTarget,
    },
    /// A repository ALREADY open on this host, probed solely to discover its
    /// existing on-disk linked worktrees before creating new ones.
    OpenRepoWorktrees {
        space_index: usize,
        repo_path: String,
        target: ProbeTarget,
    },
}

impl ProbeJob {
    pub(super) fn target(&self) -> &ProbeTarget {
        match self {
            Self::MissingSpace { target, .. } | Self::OpenRepoWorktrees { target, .. } => target,
        }
    }
}

/// Build the deduplicated union of top-level spaces and (when present in
/// `hosts`) linked Git worktrees across all inspected hosts.
pub(super) fn build_union(hosts: &[InspectedHost]) -> Union {
    let mut union = Union::default();
    // Pass 1: all non-linked (top-level) spaces.
    for host in hosts {
        for space in &host.spaces {
            if space.git.as_ref().is_some_and(|git| git.linked) {
                continue;
            }
            upsert_top_level(&mut union.spaces, host, space);
        }
    }
    // Pass 2: all linked Git worktrees, ensuring their parent repository exists
    // in `union.spaces` so destination hosts can clone/locate it first.
    for host in hosts {
        for space in &host.spaces {
            let Some(git) = space.git.as_ref().filter(|git| git.linked) else {
                continue;
            };
            if git.head.is_empty() && git.branch.is_none() {
                continue;
            }
            let repo_index = ensure_repo_parent(&mut union.spaces, host, git);
            if let Some(existing) = union
                .worktrees
                .iter_mut()
                .find(|wt| wt.repo_index == repo_index && same_worktree_ref(wt, git))
            {
                if !existing.custom && space.custom {
                    existing.label = space.label.clone();
                    existing.custom = true;
                }
                if existing.origin.is_none() && git.origin.is_some() {
                    existing.origin = git.origin.clone();
                }
                existing.dirty_on_source |= git.dirty;
                continue;
            }
            let label = if space.custom {
                space.label.clone()
            } else {
                git.branch.clone().unwrap_or_else(|| space.label.clone())
            };
            union.worktrees.push(UnionWorktree {
                repo_index,
                label,
                custom: space.custom,
                branch: git.branch.clone(),
                head: git.head.clone(),
                dirty_on_source: git.dirty,
                source_host: host.host.clone(),
                source_key: git.repo_key.clone(),
                origin: git.origin.clone(),
            });
        }
    }
    union
}

/// Build a single-project [`Union`] containing ONLY the repository (main
/// checkout + all open linked worktrees) matching `project_cwd` on `source`.
pub(super) fn build_project_union(source: &InspectedHost, project_cwd: &str) -> Option<Union> {
    let needle = project_cwd.trim_end_matches('/');
    let matched = source.spaces.iter().find(|space| {
        space.path.trim_end_matches('/') == needle
            || space.requested_cwd.trim_end_matches('/') == needle
            || space
                .git
                .as_ref()
                .and_then(|git| git.repo_root.as_deref())
                .is_some_and(|root| root.trim_end_matches('/') == needle)
    })?;
    let target_git = matched.git.as_ref()?;
    let filtered = InspectedHost {
        spaces: source
            .spaces
            .iter()
            .filter(|space| {
                space.git.as_ref().is_some_and(|git| {
                    git.repo_key == target_git.repo_key
                        || same_git(&target_git.identity, &git.identity)
                })
            })
            .cloned()
            .collect(),
        ..source.clone()
    };
    Some(build_union(&[filtered]))
}

fn upsert_top_level(
    spaces: &mut Vec<UnionSpace>,
    host: &InspectedHost,
    space: &InspectedSpace,
) -> usize {
    if let Some(index) = spaces.iter().position(|entry| same_space(entry, space)) {
        let existing = &mut spaces[index];
        existing.open_somewhere = true;
        if !existing.custom && space.custom {
            existing.label = space.label.clone();
            existing.custom = true;
        }
        match (&mut existing.git, &space.git) {
            (None, Some(git)) => {
                existing.git = Some(UnionGit {
                    source_host: host.host.clone(),
                    repo_key: git.repo_key.clone(),
                    identity: git.identity.clone(),
                    origin: git.origin.clone(),
                });
            }
            (Some(existing_git), Some(git)) if existing_git.origin.is_none() => {
                if let Some(origin) = &git.origin {
                    existing_git.origin = Some(origin.clone());
                    existing_git.source_host = host.host.clone();
                    existing_git.repo_key = git.repo_key.clone();
                }
            }
            _ => {}
        }
        if existing.relative.is_none() && space.relative.is_some() {
            existing.relative = space.relative.clone();
        }
        return index;
    }
    let relative = space.relative.clone().or_else(|| {
        space
            .git
            .as_ref()
            .map(|git| sanitized_name(&git.identity.name))
    });
    spaces.push(UnionSpace {
        label: space.label.clone(),
        custom: space.custom,
        relative,
        source_path: space.path.clone(),
        git: space.git.as_ref().map(|git| UnionGit {
            source_host: host.host.clone(),
            repo_key: git.repo_key.clone(),
            identity: git.identity.clone(),
            origin: git.origin.clone(),
        }),
        open_somewhere: true,
    });
    spaces.len() - 1
}

fn ensure_repo_parent(
    spaces: &mut Vec<UnionSpace>,
    host: &InspectedHost,
    git: &InspectedGit,
) -> usize {
    if let Some(index) = spaces.iter().position(|entry| {
        entry
            .git
            .as_ref()
            .is_some_and(|existing| same_git(&existing.identity, &git.identity))
    }) {
        let existing = &mut spaces[index];
        if let Some(existing_git) = existing.git.as_mut()
            && existing_git.origin.is_none()
            && git.origin.is_some()
        {
            existing_git.origin = git.origin.clone();
            existing_git.source_host = host.host.clone();
            existing_git.repo_key = git.repo_key.clone();
        }
        return index;
    }
    let relative = git
        .repo_relative
        .clone()
        .unwrap_or_else(|| sanitized_name(&git.identity.name));
    spaces.push(UnionSpace {
        label: git.identity.name.clone(),
        custom: false,
        relative: Some(relative),
        source_path: git.repo_root.clone().unwrap_or_default(),
        git: Some(UnionGit {
            source_host: host.host.clone(),
            repo_key: git.repo_key.clone(),
            identity: git.identity.clone(),
            origin: git.origin.clone(),
        }),
        open_somewhere: false,
    });
    spaces.len() - 1
}

/// Which top-level spaces and open repositories on `host` need probing.
pub(super) fn probe_jobs_for_host(host: &InspectedHost, union: &Union) -> Vec<ProbeJob> {
    let mut jobs = Vec::new();
    for (index, space) in union.spaces.iter().enumerate() {
        let has_missing_worktrees = !missing_worktrees_for_repo(host, union, index).is_empty();
        if let Some(open) = find_open_repo_or_space(host, space) {
            if has_missing_worktrees && let Some(repo_path) = repo_root_of(open) {
                jobs.push(ProbeJob::OpenRepoWorktrees {
                    space_index: index,
                    repo_path: repo_path.clone(),
                    target: ProbeTarget::Absolute(repo_path),
                });
            }
            continue;
        }
        if !space.open_somewhere && !has_missing_worktrees {
            continue;
        }
        let target = match &space.relative {
            Some(relative) => ProbeTarget::UnderHome(relative.clone()),
            None => ProbeTarget::Absolute(space.source_path.clone()),
        };
        jobs.push(ProbeJob::MissingSpace {
            space_index: index,
            target,
        });
    }
    jobs
}

/// Turn one host's probe results into ordered planned operations and skips:
/// each repository's clone/open comes strictly before its linked worktrees.
pub(super) fn classify_probes(
    host: &InspectedHost,
    union: &Union,
    jobs: &[ProbeJob],
    probes: &[ProbeState],
) -> (Vec<PlannedOp>, Vec<SkippedOp>) {
    let mut operations = Vec::new();
    let mut skipped = Vec::new();
    for (job, probe) in jobs.iter().zip(probes) {
        match job {
            ProbeJob::MissingSpace { space_index, .. } => {
                let space = &union.spaces[*space_index];
                let missing_wts = missing_worktrees_for_repo(host, union, *space_index);
                if let Some(git) = &space.git {
                    classify_git(
                        host,
                        space,
                        git,
                        probe,
                        &missing_wts,
                        &mut operations,
                        &mut skipped,
                    );
                } else {
                    classify_plain(host, space, probe, &mut operations, &mut skipped);
                }
            }
            ProbeJob::OpenRepoWorktrees {
                space_index,
                repo_path,
                ..
            } => {
                let space = &union.spaces[*space_index];
                let missing_wts = missing_worktrees_for_repo(host, union, *space_index);
                let existing_wts = match probe {
                    ProbeState::Repo { worktrees, .. } => worktrees.as_slice(),
                    _ => &[],
                };
                emit_worktree_ops(
                    host,
                    space,
                    repo_path,
                    existing_wts,
                    &missing_wts,
                    &mut operations,
                );
            }
        }
    }
    (operations, skipped)
}

fn classify_git(
    host: &InspectedHost,
    space: &UnionSpace,
    git: &UnionGit,
    probe: &ProbeState,
    missing_wts: &[&UnionWorktree],
    operations: &mut Vec<PlannedOp>,
    skipped: &mut Vec<SkippedOp>,
) {
    match probe {
        ProbeState::Repo {
            path,
            remotes,
            worktrees,
            ..
        } => {
            let candidate = RepoIdentity {
                name: git.identity.name.clone(),
                remotes: remotes.clone(),
            };
            if same_git(&git.identity, &candidate) {
                if space.open_somewhere {
                    operations.push(PlannedOp {
                        endpoint_id: host.endpoint_id.clone(),
                        host_label: host.label.clone(),
                        space_label: space.label.clone(),
                        repo_label: None,
                        custom: space.custom,
                        path: path.clone(),
                        action: Action::OpenExisting,
                    });
                }
                emit_worktree_ops(host, space, path, worktrees, missing_wts, operations);
            } else {
                skipped.push(SkippedOp {
                    endpoint_id: host.endpoint_id.clone(),
                    host_label: host.label.clone(),
                    space_label: space.label.clone(),
                    path: path.clone(),
                    reason: SkipReason::Occupied,
                });
            }
        }
        ProbeState::Free { path } => {
            operations.push(PlannedOp {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                space_label: space.label.clone(),
                repo_label: None,
                custom: space.custom,
                path: path.clone(),
                action: Action::Clone {
                    source_host: git.source_host.clone(),
                    source_key: git.repo_key.clone(),
                    origin: git.origin.clone(),
                },
            });
            emit_worktree_ops(host, space, path, &[], missing_wts, operations);
        }
        ProbeState::Dir { path } | ProbeState::Occupied { path } => {
            skipped.push(SkippedOp {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                space_label: space.label.clone(),
                path: path.clone(),
                reason: SkipReason::Occupied,
            });
        }
    }
}

fn emit_worktree_ops(
    host: &InspectedHost,
    repo: &UnionSpace,
    repo_path: &str,
    existing_wts: &[(String, String)],
    missing_wts: &[&UnionWorktree],
    operations: &mut Vec<PlannedOp>,
) {
    let repo_name = repo
        .git
        .as_ref()
        .map_or(repo.label.as_str(), |git| git.identity.name.as_str());
    for wt in missing_wts {
        // If a worktree for this branch already exists on disk (and isn't the
        // main checkout we're already opening), just open it as existing!
        if let Some(branch) = wt.branch.as_deref()
            && let Some((_, existing_path)) = existing_wts.iter().find(|(b, _)| b == branch)
        {
            if existing_path.trim_end_matches('/') == repo_path.trim_end_matches('/') {
                continue;
            }
            operations.push(PlannedOp {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                space_label: wt.label.clone(),
                repo_label: Some(repo.label.clone()),
                custom: wt.custom,
                path: existing_path.clone(),
                action: Action::OpenExisting,
            });
            continue;
        }
        operations.push(PlannedOp {
            endpoint_id: host.endpoint_id.clone(),
            host_label: host.label.clone(),
            space_label: wt.label.clone(),
            repo_label: Some(repo.label.clone()),
            custom: wt.custom,
            path: repo_path.to_owned(),
            action: Action::CreateWorktree {
                source_host: wt.source_host.clone(),
                source_key: wt.source_key.clone(),
                repo_path: repo_path.to_owned(),
                repo_name: repo_name.to_owned(),
                branch: wt.branch.clone(),
                head: wt.head.clone(),
                origin: wt.origin.clone(),
                dirty_on_source: wt.dirty_on_source,
            },
        });
    }
}

fn classify_plain(
    host: &InspectedHost,
    space: &UnionSpace,
    probe: &ProbeState,
    operations: &mut Vec<PlannedOp>,
    skipped: &mut Vec<SkippedOp>,
) {
    match probe {
        ProbeState::Dir { path } | ProbeState::Repo { path, .. } => {
            operations.push(PlannedOp {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                space_label: space.label.clone(),
                repo_label: None,
                custom: space.custom,
                path: path.clone(),
                action: Action::OpenExisting,
            });
        }
        ProbeState::Occupied { path } => {
            skipped.push(SkippedOp {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                space_label: space.label.clone(),
                path: path.clone(),
                reason: SkipReason::Occupied,
            });
        }
        ProbeState::Free { path } => {
            skipped.push(SkippedOp {
                endpoint_id: host.endpoint_id.clone(),
                host_label: host.label.clone(),
                space_label: space.label.clone(),
                path: path.clone(),
                reason: SkipReason::MissingFolder,
            });
        }
    }
}

fn missing_worktrees_for_repo<'a>(
    host: &InspectedHost,
    union: &'a Union,
    repo_index: usize,
) -> Vec<&'a UnionWorktree> {
    let Some(repo_git) = union.spaces[repo_index].git.as_ref() else {
        return Vec::new();
    };
    union
        .worktrees
        .iter()
        .filter(|wt| wt.repo_index == repo_index)
        .filter(|wt| {
            !host.spaces.iter().any(|open| {
                open.git.as_ref().is_some_and(|open_git| {
                    same_git(&repo_git.identity, &open_git.identity)
                        && same_worktree_ref(wt, open_git)
                })
            })
        })
        .collect()
}

fn find_open_repo_or_space<'a>(
    host: &'a InspectedHost,
    entry: &UnionSpace,
) -> Option<&'a InspectedSpace> {
    // Prefer an open main checkout matching this entry.
    if let Some(found) = host
        .spaces
        .iter()
        .find(|open| !open.git.as_ref().is_some_and(|g| g.linked) && same_space(entry, open))
    {
        return Some(found);
    }
    // Otherwise, if this is a synthesized parent repo (not open as a main
    // checkout anywhere), any open linked worktree of the same repo on `host`
    // already tells us the destination repo exists on disk.
    if !entry.open_somewhere
        && let Some(entry_git) = &entry.git
    {
        return host.spaces.iter().find(|open| {
            open.git
                .as_ref()
                .is_some_and(|open_git| same_git(&entry_git.identity, &open_git.identity))
        });
    }
    None
}

fn repo_root_of(space: &InspectedSpace) -> Option<String> {
    space
        .git
        .as_ref()
        .and_then(|git| git.repo_root.clone())
        .or_else(|| Some(space.path.clone()))
}

fn same_worktree_ref(wt: &UnionWorktree, open: &InspectedGit) -> bool {
    match (&wt.branch, &open.branch) {
        (Some(a), Some(b)) => a == b,
        (None, None) => !wt.head.is_empty() && wt.head == open.head,
        _ => false,
    }
}

/// Whether `entry` in the union and `open` on some host represent the same
/// top-level space.
fn same_space(entry: &UnionSpace, open: &InspectedSpace) -> bool {
    if let (Some(a), Some(b)) = (&entry.git, &open.git) {
        if matches!(
            a.identity.matches(&b.identity),
            Some(MatchReason::Origin | MatchReason::Remote)
        ) {
            return true;
        }
        if a.identity.remotes.is_empty()
            && b.identity.remotes.is_empty()
            && same_path_key(entry, open)
        {
            return true;
        }
        return false;
    }
    same_path_key(entry, open)
}

fn same_path_key(entry: &UnionSpace, open: &InspectedSpace) -> bool {
    match (&entry.relative, &open.relative) {
        (Some(a), Some(b)) => a == b,
        (None, None) => entry.source_path == open.path,
        _ => false,
    }
}

/// Whether two Git repositories are the same repo: matching remotes, or both
/// without remotes (same name).
pub(super) fn same_git(expected: &RepoIdentity, candidate: &RepoIdentity) -> bool {
    match expected.matches(candidate) {
        Some(MatchReason::Origin | MatchReason::Remote) => true,
        Some(MatchReason::Name) => expected.remotes.is_empty() && candidate.remotes.is_empty(),
        None => false,
    }
}
