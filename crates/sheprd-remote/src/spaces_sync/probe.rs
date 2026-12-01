//! Batched host inspection and target path probing for space sync.
//!
//! Each connected host runs at most two shell scripts during planning: one to
//! resolve `$HOME` and classify its currently open spaces (and optionally its
//! linked Git worktrees), and one to check whether candidate missing spaces or
//! worktrees already exist on disk.

use super::{
    HostInput, MAX_SPACES_PER_HOST, OpenSpace,
    error::{Error, Result},
};
use crate::teleport::{
    Host,
    remote::{RemoteId, RepoIdentity, parse_remotes},
};
use sheprd_client::shell_quote;
use std::sync::atomic::{AtomicBool, Ordering};

/// Sentinel separating records in batched script output.
const SEP: &str = "===SHEPRD_SYNC_SEP===";
/// Sentinel separating remotes from `git worktree list --porcelain` in probe output.
const WT_SEP: &str = "===SHEPRD_SYNC_WT===";

/// What inspecting one host reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InspectedHost {
    pub endpoint_id: String,
    pub label: String,
    pub host: Host,
    pub home: String,
    pub spaces: Vec<InspectedSpace>,
}

/// One open space on a host after inspecting its folder and Git metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InspectedSpace {
    pub label: String,
    pub custom: bool,
    /// Caller-supplied path before physical symlink resolution.
    pub requested_cwd: String,
    /// Physical path on this host.
    pub path: String,
    /// Path relative to this host's physical `$HOME`, when strictly inside it.
    pub relative: Option<String>,
    /// Git repository metadata when `path` is a checkout's root directory.
    pub git: Option<InspectedGit>,
}

/// Git metadata for a checkout root (main checkout or linked worktree).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InspectedGit {
    pub repo_key: String,
    /// Physical path of the main checkout root when derivable from `repo_key`.
    pub repo_root: Option<String>,
    /// Main checkout's path relative to `$HOME`, when strictly inside it.
    pub repo_relative: Option<String>,
    pub identity: RepoIdentity,
    pub origin: Option<String>,
    pub linked: bool,
    /// Checked-out branch name (`None` when detached).
    pub branch: Option<String>,
    /// Current `HEAD` commit SHA (empty if unborn).
    pub head: String,
    /// Whether the checkout has modified, staged, or untracked files.
    pub dirty: bool,
}

/// One candidate path to probe on a destination host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProbeTarget {
    /// `$HOME/<relative>` on the destination host.
    UnderHome(String),
    /// An absolute path on the destination host.
    Absolute(String),
}

/// What probing one candidate path on a destination host found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProbeState {
    /// Directory is a Git checkout with `key`, parsed `remotes`, and existing
    /// checked-out worktrees as `(branch_name, path)`.
    Repo {
        path: String,
        key: String,
        remotes: Vec<(String, RemoteId)>,
        worktrees: Vec<(String, String)>,
    },
    /// An existing non-Git directory.
    Dir { path: String },
    /// Something other than a directory exists at `path`.
    Occupied { path: String },
    /// Nothing exists at `path`.
    Free { path: String },
}

/// Inspect one host's `$HOME` and all of its open spaces in a single script.
pub(super) fn inspect_host(
    input: &HostInput,
    include_worktrees: bool,
    cancelled: &AtomicBool,
) -> Result<InspectedHost> {
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let spaces: Vec<&OpenSpace> = input
        .spaces
        .iter()
        .filter(|space| usable_path(&space.cwd))
        .take(MAX_SPACES_PER_HOST)
        .collect();
    let script = build_inspect_script(&spaces, include_worktrees);
    let output = input.host.capture(&script, cancelled)?;
    let (home, inspected) = parse_inspect_output(
        &String::from_utf8_lossy(&output),
        &spaces,
        include_worktrees,
    );
    Ok(InspectedHost {
        endpoint_id: input.endpoint_id.clone(),
        label: input.label.clone(),
        host: input.host.clone(),
        home,
        spaces: inspected,
    })
}

/// Probe candidate target paths on a destination host in a single script.
pub(super) fn probe_host(
    host: &Host,
    targets: &[ProbeTarget],
    cancelled: &AtomicBool,
) -> Result<Vec<ProbeState>> {
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let script = build_probe_script(targets);
    let output = host.capture(&script, cancelled)?;
    Ok(parse_probe_output(
        &String::from_utf8_lossy(&output),
        targets.len(),
    ))
}

/// Reject empty paths or paths containing NUL/newline bytes that could break
/// line-oriented script parsing.
pub(super) fn usable_path(path: &str) -> bool {
    !path.is_empty() && !path.contains('\0') && !path.contains('\n') && !path.contains('\r')
}

/// The checkout's path relative to physical `home`, when strictly inside it.
pub(super) fn relative_under_home(home: &str, path: &str) -> Option<String> {
    let home = home.trim_end_matches('/');
    let path = path.trim_end_matches('/');
    if home.is_empty() || path.is_empty() || path == home {
        return None;
    }
    let rest = path.strip_prefix(home)?.strip_prefix('/')?;
    if rest.is_empty() || rest.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return None;
    }
    Some(rest.to_owned())
}

/// A safe single-segment directory name under `$HOME` for a Git repo whose
/// source lived outside `$HOME`.
pub(super) fn sanitized_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    match name.trim_matches('.') {
        "" => "repository".to_owned(),
        _ => name,
    }
}

pub(super) fn build_inspect_script(spaces: &[&OpenSpace], include_worktrees: bool) -> String {
    let mut body = String::from(
        "home=$(cd -P -- \"$HOME\" 2>/dev/null && pwd -P || printf '%s' \"$HOME\")\n\
         printf '%s\\n' \"$home\"\n",
    );
    let linked_block = if include_worktrees {
        "printf 'linked %s\\n' \"$cdir\"\n\
         branch=$(git -C \"$phys\" symbolic-ref --quiet --short HEAD 2>/dev/null || :)\n\
         head=$(git -C \"$phys\" rev-parse --verify HEAD 2>/dev/null || :)\n\
         if [ -n \"$(git -C \"$phys\" status --porcelain 2>/dev/null || :)\" ]; then dirty=1; else dirty=0; fi\n\
         origin=$(git -C \"$phys\" remote get-url origin 2>/dev/null || :)\n\
         printf 'branch %s\\nhead %s\\ndirty %s\\norigin %s\\n' \"$branch\" \"$head\" \"$dirty\" \"$origin\"\n\
         git -C \"$phys\" remote -v 2>/dev/null || :\n"
    } else {
        "printf 'linked\\n'\n"
    };
    for space in spaces {
        let quoted = shell_quote(&space.cwd);
        body.push_str(&format!(
            "printf '{SEP}\\n'\n\
             p={quoted}\n\
             if [ -d \"$p\" ]; then\n\
                 phys=$(cd -P -- \"$p\" 2>/dev/null && pwd -P || printf '%s' \"$p\")\n\
                 printf '%s\\n' \"$phys\"\n\
                 top=$(git -C \"$phys\" rev-parse --path-format=absolute --show-toplevel 2>/dev/null || :)\n\
                 gdir=$(git -C \"$phys\" rev-parse --path-format=absolute --git-dir 2>/dev/null || :)\n\
                 cdir=$(git -C \"$phys\" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || :)\n\
                 if [ -n \"$cdir\" ] && [ -n \"$top\" ] && [ \"$phys\" = \"$top\" ]; then\n\
                     if [ \"$gdir\" != \"$cdir\" ]; then\n\
                         {linked_block}\
                     else\n\
                         printf 'repo %s\\n' \"$cdir\"\n\
                         branch=$(git -C \"$phys\" symbolic-ref --quiet --short HEAD 2>/dev/null || :)\n\
                         head=$(git -C \"$phys\" rev-parse --verify HEAD 2>/dev/null || :)\n\
                         origin=$(git -C \"$phys\" remote get-url origin 2>/dev/null || :)\n\
                         printf 'branch %s\\nhead %s\\ndirty 0\\norigin %s\\n' \"$branch\" \"$head\" \"$origin\"\n\
                         git -C \"$phys\" remote -v 2>/dev/null || :\n\
                     fi\n\
                 else\n\
                     printf 'dir\\n'\n\
                 fi\n\
             else\n\
                 printf '%s\\nmissing\\n' \"$p\"\n\
             fi\n"
        ));
    }
    body
}

pub(super) fn parse_inspect_output(
    output: &str,
    spaces: &[&OpenSpace],
    include_worktrees: bool,
) -> (String, Vec<InspectedSpace>) {
    let mut sections = output.split(SEP);
    let home = sections
        .next()
        .and_then(|head| head.lines().next())
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_owned();
    let mut inspected = Vec::new();
    for (space, section) in spaces.iter().zip(sections) {
        let mut lines = section.lines().skip_while(|line| line.is_empty());
        let Some(phys) = lines.next() else {
            continue;
        };
        let phys = phys.trim_end_matches('/');
        if phys.is_empty() {
            continue;
        }
        let Some(kind) = lines.next() else {
            continue;
        };
        if kind == "missing" || (!home.is_empty() && phys == home) {
            continue;
        }
        if kind == "linked" && !include_worktrees {
            continue;
        }
        let relative = relative_under_home(&home, phys);
        let git = if let Some(key) = kind.strip_prefix("repo ") {
            Some(parse_git_fields(
                &home,
                phys,
                key,
                false,
                &space.label,
                &mut lines,
            ))
        } else if let Some(key) = kind.strip_prefix("linked ") {
            if !include_worktrees {
                continue;
            }
            Some(parse_git_fields(
                &home,
                phys,
                key,
                true,
                &space.label,
                &mut lines,
            ))
        } else {
            None
        };
        inspected.push(InspectedSpace {
            label: space.label.clone(),
            custom: space.custom,
            requested_cwd: space.cwd.clone(),
            path: phys.to_owned(),
            relative,
            git,
        });
    }
    (home, inspected)
}

fn parse_git_fields<'a>(
    home: &str,
    phys: &str,
    key: &str,
    linked: bool,
    fallback_label: &str,
    lines: &mut impl Iterator<Item = &'a str>,
) -> InspectedGit {
    let branch = lines
        .next()
        .and_then(|line| line.strip_prefix("branch "))
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(str::to_owned);
    let head = lines
        .next()
        .and_then(|line| line.strip_prefix("head "))
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let dirty = lines
        .next()
        .and_then(|line| line.strip_prefix("dirty "))
        .map(str::trim)
        .is_some_and(|flag| flag == "1");
    let origin = lines
        .next()
        .and_then(|line| line.strip_prefix("origin "))
        .map(str::trim)
        .filter(|url| RemoteId::parse(url).is_some())
        .map(str::to_owned);
    let rest = lines.collect::<Vec<_>>().join("\n");
    let repo_root = key
        .trim_end_matches('/')
        .strip_suffix("/.git")
        .filter(|root| !root.is_empty())
        .map(str::to_owned)
        .or_else(|| (!linked).then(|| phys.to_owned()));
    let repo_relative = repo_root
        .as_deref()
        .and_then(|root| relative_under_home(home, root));
    let name = repo_root
        .as_deref()
        .unwrap_or(phys)
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_label)
        .to_owned();
    InspectedGit {
        repo_key: key.to_owned(),
        repo_root,
        repo_relative,
        identity: RepoIdentity {
            name,
            remotes: parse_remotes(&rest),
        },
        origin,
        linked,
        branch,
        head,
        dirty,
    }
}

pub(super) fn build_probe_script(targets: &[ProbeTarget]) -> String {
    let mut body =
        String::from("home=$(cd -P -- \"$HOME\" 2>/dev/null && pwd -P || printf '%s' \"$HOME\")\n");
    for target in targets {
        let path_expr = match target {
            ProbeTarget::UnderHome(relative) => format!("\"$home\"/{}", shell_quote(relative)),
            ProbeTarget::Absolute(path) => shell_quote(path),
        };
        body.push_str(&format!(
            "printf '{SEP}\\n'\n\
             p={path_expr}\n\
             printf '%s\\n' \"$p\"\n\
             if [ -d \"$p\" ]; then\n\
                 phys=$(cd -P -- \"$p\" 2>/dev/null && pwd -P || printf '%s' \"$p\")\n\
                 top=$(git -C \"$phys\" rev-parse --path-format=absolute --show-toplevel 2>/dev/null || :)\n\
                 cdir=$(git -C \"$phys\" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || :)\n\
                 if [ -n \"$cdir\" ] && [ -n \"$top\" ] && [ \"$phys\" = \"$top\" ]; then\n\
                     printf 'repo %s\\n' \"$cdir\"\n\
                     git -C \"$phys\" remote -v 2>/dev/null || :\n\
                     printf '{WT_SEP}\\n'\n\
                     git -C \"$phys\" worktree list --porcelain 2>/dev/null || :\n\
                 else\n\
                     printf 'dir\\n'\n\
                 fi\n\
             elif [ -e \"$p\" ] || [ -L \"$p\" ]; then\n\
                 printf 'occupied\\n'\n\
             else\n\
                 printf 'free\\n'\n\
             fi\n"
        ));
    }
    body
}

pub(super) fn parse_probe_output(output: &str, count: usize) -> Vec<ProbeState> {
    let mut results = Vec::with_capacity(count);
    for section in output.split(SEP).skip(1).take(count) {
        let mut lines = section.lines().skip_while(|line| line.is_empty());
        let path = lines.next().unwrap_or_default().to_owned();
        let state = lines.next().unwrap_or_default();
        if let Some(key) = state.strip_prefix("repo ") {
            let body = lines.collect::<Vec<_>>().join("\n");
            let (remotes_text, wt_text) = body.split_once(WT_SEP).unwrap_or((&body, ""));
            results.push(ProbeState::Repo {
                path,
                key: key.to_owned(),
                remotes: parse_remotes(remotes_text),
                worktrees: parse_porcelain_branches(wt_text),
            });
        } else if state == "dir" {
            results.push(ProbeState::Dir { path });
        } else if state == "occupied" {
            results.push(ProbeState::Occupied { path });
        } else {
            results.push(ProbeState::Free { path });
        }
    }
    results
}

fn parse_porcelain_branches(porcelain: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current_path: Option<&str> = None;
    let mut current_branch: Option<&str> = None;
    let mut prunable = false;
    for line in porcelain.lines().chain(std::iter::once("")) {
        if line.is_empty() {
            if !prunable && let (Some(branch), Some(path)) = (current_branch, current_path) {
                out.push((branch.to_owned(), path.to_owned()));
            }
            current_path = None;
            current_branch = None;
            prunable = false;
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            current_path = Some(path);
        } else if line.starts_with("prunable") {
            prunable = true;
        } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
            current_branch = Some(branch);
        }
    }
    out
}
