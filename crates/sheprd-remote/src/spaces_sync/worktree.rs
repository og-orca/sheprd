//! Creating a synced linked Git worktree on a destination host.
//!
//! Ensures the source worktree's commit is present in the destination
//! repository (fetching from `origin` when reachable, or transferring a small
//! Git bundle from the source host for unpushed commits), then adds a linked
//! worktree under `$HOME/.herdr/worktrees/<repo>/<branch-slug>` and sets
//! upstream tracking so pull request badges attach automatically.

use super::error::{Error, Result};
use crate::teleport::{
    Host, Step, git,
    host::{TRANSFER_IDLE, TRANSFER_OUTPUT},
};
use sheprd_client::{ScriptLimits, herdr::worktree::ROOT as WORKTREES_ROOT, shell_quote};
use std::{
    io::{self, Seek},
    sync::atomic::{AtomicBool, Ordering},
};

const TRANSFER: ScriptLimits = ScriptLimits {
    output: TRANSFER_OUTPUT,
    idle: TRANSFER_IDLE,
};

/// Parameters needed to materialize one linked worktree on a destination host.
#[derive(Debug, Clone)]
pub(super) struct WorktreeSpec<'a> {
    pub source_host: &'a Host,
    pub source_key: &'a str,
    pub destination: &'a Host,
    pub repo_path: &'a str,
    pub repo_name: &'a str,
    pub branch: Option<&'a str>,
    pub head: &'a str,
    pub origin: Option<&'a str>,
}

/// Sanitize a repository or branch name into a safe single path segment,
/// matching Herdr's worktree directory naming convention.
pub(super) fn slug(text: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(text.len().min(64));
    let mut last_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.') {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '.');
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Ensure the commit `spec.head` is in `spec.repo_path` on `spec.destination`,
/// create (or reuse) a linked worktree for `spec.branch` / `spec.head`, and
/// return its physical path on `spec.destination`.
pub(super) fn create_worktree(spec: &WorktreeSpec<'_>, cancelled: &AtomicBool) -> Result<String> {
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    // 1. Reuse an existing worktree on destination if this branch is already checked out.
    if let Some(branch) = spec.branch
        && let Some(existing) =
            find_checked_out_branch(spec.destination, spec.repo_path, branch, cancelled)?
    {
        return Ok(existing);
    }

    // 2. Make sure `spec.head` exists in the destination repo.
    if !has_commit(spec.destination, spec.repo_path, spec.head, cancelled)? {
        let fetched = if spec.origin.is_some()
            && let Some(branch) = spec.branch
        {
            fetch_from_origin(spec.destination, spec.repo_path, branch, cancelled)?;
            has_commit(spec.destination, spec.repo_path, spec.head, cancelled)?
        } else {
            false
        };
        if !fetched {
            transfer_commit_bundle(
                spec.source_host,
                spec.source_key,
                spec.destination,
                spec.repo_path,
                spec.branch,
                spec.head,
                cancelled,
            )?;
        }
    }

    // 3. Create the linked worktree under `$HOME/.herdr/worktrees/<repo>/<slug>`.
    let repo_dir = slug(spec.repo_name, "repository");
    let wt_base = match spec.branch {
        Some(branch) => slug(branch, "worktree"),
        None => slug(&spec.head[..spec.head.len().min(10)], "detached"),
    };
    let add_script =
        build_add_worktree_script(spec.repo_path, &repo_dir, &wt_base, spec.branch, spec.head);
    let output = spec.destination.capture(&add_script, cancelled)?;
    let created = String::from_utf8_lossy(&output)
        .lines()
        .last()
        .unwrap_or_default()
        .trim()
        .to_owned();
    if created.is_empty() {
        return Err(Error::WorktreePathMissing);
    }
    Ok(created)
}

fn find_checked_out_branch(
    destination: &Host,
    repo_path: &str,
    branch: &str,
    cancelled: &AtomicBool,
) -> Result<Option<String>> {
    let body = format!(
        "git -C {repo} worktree list --porcelain 2>/dev/null || :\n",
        repo = shell_quote(repo_path)
    );
    let output = destination.capture(&body, cancelled)?;
    let text = String::from_utf8_lossy(&output);
    Ok(parse_worktree_for_branch(&text, branch))
}

/// Parse `git worktree list --porcelain` and return the path of the worktree
/// currently checked out on `refs/heads/<branch>`, if any.
pub(super) fn parse_worktree_for_branch(porcelain: &str, branch: &str) -> Option<String> {
    let wanted = format!("refs/heads/{branch}");
    let mut current_path: Option<&str> = None;
    let mut current_branch: Option<&str> = None;
    let mut prunable = false;
    for line in porcelain.lines().chain(std::iter::once("")) {
        if line.is_empty() {
            if !prunable
                && current_branch == Some(wanted.as_str())
                && let Some(path) = current_path
            {
                return Some(path.to_owned());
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
        } else if let Some(found) = line.strip_prefix("branch ") {
            current_branch = Some(found);
        }
    }
    None
}

fn has_commit(
    destination: &Host,
    repo_path: &str,
    head: &str,
    cancelled: &AtomicBool,
) -> Result<bool> {
    if head.is_empty() {
        return Ok(false);
    }
    let body = format!(
        "if git -C {repo} cat-file -e {rev} 2>/dev/null; then printf 'yes\\n'; else printf 'no\\n'; fi\n",
        repo = shell_quote(repo_path),
        rev = shell_quote(&format!("{head}^{{commit}}")),
    );
    let output = destination.capture(&body, cancelled)?;
    Ok(String::from_utf8_lossy(&output).trim() == "yes")
}

fn fetch_from_origin(
    destination: &Host,
    repo_path: &str,
    branch: &str,
    cancelled: &AtomicBool,
) -> Result<()> {
    let body = format!(
        r#"GIT_TERMINAL_PROMPT=0
GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=15"
export GIT_TERMINAL_PROMPT GIT_SSH_COMMAND
git -C {repo} fetch -q origin -- {refspec} </dev/null 2>/dev/null || :
"#,
        repo = shell_quote(repo_path),
        refspec = shell_quote(&format!("refs/heads/{branch}:refs/remotes/origin/{branch}")),
    );
    let _ = destination.capture(&body, cancelled)?;
    Ok(())
}

fn transfer_commit_bundle(
    source: &Host,
    source_key: &str,
    destination: &Host,
    repo_path: &str,
    branch: Option<&str>,
    head: &str,
    cancelled: &AtomicBool,
) -> Result<()> {
    let ref_arg = match branch {
        Some(branch) => format!("refs/heads/{branch}"),
        None => head.to_owned(),
    };
    let bundle_body = format!(
        r#"t=$(mktemp -d "${{TMPDIR:-/tmp}}/herdr-sync.XXXXXXXXXX")
trap 'rm -rf "$t"' EXIT
if ! git --git-dir {key} bundle create -q "$t/bundle" {ref_arg} >&2 2>/dev/null; then
    git --git-dir {key} bundle create -q "$t/bundle" {head} >&2
fi
cat "$t/bundle"
"#,
        key = shell_quote(source_key),
        ref_arg = shell_quote(&ref_arg),
        head = shell_quote(head),
    );
    let mut bundle = tempfile::tempfile()
        .map_err(|error| Error::Teleport(crate::teleport::Error::LocalFile(error)))?;
    source.run(
        Step::Clone,
        &bundle_body,
        io::empty(),
        &mut bundle,
        TRANSFER,
        cancelled,
    )?;
    bundle
        .rewind()
        .map_err(|error| Error::Teleport(crate::teleport::Error::LocalFile(error)))?;
    let uploaded = git::upload(destination, bundle, cancelled)?;
    let fetch_body = format!(
        r#"if ! git -C {repo} fetch -q {bundle} {ref_arg} 2>/dev/null; then
    git -C {repo} fetch -q {bundle} {head}
fi
"#,
        repo = shell_quote(repo_path),
        bundle = shell_quote(&uploaded),
        ref_arg = shell_quote(&ref_arg),
        head = shell_quote(head),
    );
    let fetched = destination.run(
        Step::Clone,
        &fetch_body,
        io::empty(),
        io::sink(),
        TRANSFER,
        cancelled,
    );
    let _ = git::discard_upload(destination, &uploaded, cancelled);
    fetched.map(drop).map_err(Into::into)
}

fn build_add_worktree_script(
    repo_path: &str,
    repo_dir: &str,
    wt_base: &str,
    branch: Option<&str>,
    head: &str,
) -> String {
    let setup = format!(
        r#"home=$(cd -P -- "$HOME" 2>/dev/null && pwd -P || printf '%s' "$HOME")
root="$home"/{root}/{repo_dir}
mkdir -p -- "$root"
wt="$root"/{wt_base}
n=2
while [ -e "$wt" ] || [ -L "$wt" ]; do
    wt="$root"/{wt_base}-"$n"
    n=$((n + 1))
done
"#,
        root = shell_quote(WORKTREES_ROOT),
        repo_dir = shell_quote(repo_dir),
        wt_base = shell_quote(wt_base),
    );
    let add = match branch {
        Some(branch) => format!(
            r#"if git -C {repo} show-ref --verify --quiet {ref_name}; then
    git -C {repo} worktree add -q "$wt" {branch} >&2
    if [ -n {head} ] && git -C "$wt" cat-file -e {head_commit} 2>/dev/null; then
        git -C "$wt" merge --ff-only -q {head} >/dev/null 2>&1 || :
    fi
else
    git -C {repo} worktree add -q -b {branch} "$wt" {head} >&2
fi
if git -C "$wt" show-ref --verify --quiet {remote_ref}; then
    git -C "$wt" branch --set-upstream-to={upstream} {branch} >/dev/null 2>&1 || :
fi
phys=$(cd -P -- "$wt" 2>/dev/null && pwd -P || printf '%s' "$wt")
printf '%s\n' "$phys"
"#,
            repo = shell_quote(repo_path),
            ref_name = shell_quote(&format!("refs/heads/{branch}")),
            branch = shell_quote(branch),
            head = shell_quote(head),
            head_commit = shell_quote(&format!("{head}^{{commit}}")),
            remote_ref = shell_quote(&format!("refs/remotes/origin/{branch}")),
            upstream = shell_quote(&format!("origin/{branch}")),
        ),
        None => format!(
            r#"git -C {repo} worktree add -q --detach "$wt" {head} >&2
phys=$(cd -P -- "$wt" 2>/dev/null && pwd -P || printf '%s' "$wt")
printf '%s\n' "$phys"
"#,
            repo = shell_quote(repo_path),
            head = shell_quote(head),
        ),
    };
    format!("{setup}{add}")
}
