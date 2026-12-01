#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::teleport::remote::{RemoteId, RepoIdentity};
use sheprd_client::ConnectTarget;
use std::sync::atomic::AtomicBool;

fn local_host() -> Host {
    Host::new(&ConnectTarget::Local).unwrap()
}

fn remote(url: &str) -> Vec<(String, RemoteId)> {
    vec![("origin".to_owned(), RemoteId::parse(url).unwrap())]
}

fn git_meta(
    repo_key: &str,
    repo_root: &str,
    repo_relative: Option<&str>,
    name: &str,
    origin: Option<&str>,
) -> probe::InspectedGit {
    probe::InspectedGit {
        repo_key: repo_key.into(),
        repo_root: Some(repo_root.into()),
        repo_relative: repo_relative.map(str::to_owned),
        identity: RepoIdentity {
            name: name.into(),
            remotes: origin.map_or_else(Vec::new, remote),
        },
        origin: origin.map(str::to_owned),
        linked: false,
        branch: Some("main".into()),
        head: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
        dirty: false,
    }
}

#[test]
fn relative_under_home_rejects_home_itself_and_escapes() {
    assert_eq!(
        probe::relative_under_home("/Users/alice", "/Users/alice/code/app"),
        Some("code/app".to_owned())
    );
    assert_eq!(
        probe::relative_under_home("/Users/alice/", "/Users/alice/code/app/"),
        Some("code/app".to_owned())
    );
    assert_eq!(
        probe::relative_under_home("/Users/alice", "/Users/alice"),
        None
    );
    assert_eq!(
        probe::relative_under_home("/Users/alice", "/Users/alice-other/code"),
        None
    );
    assert_eq!(probe::relative_under_home("/Users/alice", "/srv/app"), None);
    assert_eq!(
        probe::relative_under_home("/Users/alice", "/Users/alice/../bob/app"),
        None
    );
}

#[test]
fn union_deduplicates_git_repos_by_remote_across_different_paths() {
    let host_a = probe::InspectedHost {
        endpoint_id: "local".into(),
        label: "Mac".into(),
        host: local_host(),
        home: "/Users/alice".into(),
        spaces: vec![probe::InspectedSpace {
            label: "sheprd".into(),
            custom: false,
            requested_cwd: "/Users/alice/code/sheprd".into(),
            path: "/Users/alice/code/sheprd".into(),
            relative: Some("code/sheprd".into()),
            git: Some(git_meta(
                "/Users/alice/code/sheprd/.git",
                "/Users/alice/code/sheprd",
                Some("code/sheprd"),
                "sheprd",
                Some("git@github.com:penso/sheprd.git"),
            )),
        }],
    };
    let host_b = probe::InspectedHost {
        endpoint_id: "ssh:linux".into(),
        label: "Linux".into(),
        host: local_host(),
        home: "/home/alice".into(),
        spaces: vec![probe::InspectedSpace {
            label: "My Sheprd".into(),
            custom: true,
            requested_cwd: "/home/alice/src/sheprd".into(),
            path: "/home/alice/src/sheprd".into(),
            relative: Some("src/sheprd".into()),
            git: Some(git_meta(
                "/home/alice/src/sheprd/.git",
                "/home/alice/src/sheprd",
                Some("src/sheprd"),
                "sheprd",
                Some("https://github.com/penso/sheprd"),
            )),
        }],
    };

    let union = plan::build_union(&[host_a.clone(), host_b.clone()]);
    assert_eq!(union.spaces.len(), 1);
    assert_eq!(union.spaces[0].label, "My Sheprd");
    assert!(union.spaces[0].custom);
    assert!(plan::probe_jobs_for_host(&host_a, &union).is_empty());
    assert!(plan::probe_jobs_for_host(&host_b, &union).is_empty());
}

#[test]
fn classify_probes_opens_existing_clones_missing_git_and_skips_missing_plain_or_occupied() {
    let host_a = probe::InspectedHost {
        endpoint_id: "local".into(),
        label: "Mac".into(),
        host: local_host(),
        home: "/Users/alice".into(),
        spaces: vec![
            probe::InspectedSpace {
                label: "app".into(),
                custom: false,
                requested_cwd: "/Users/alice/code/app".into(),
                path: "/Users/alice/code/app".into(),
                relative: Some("code/app".into()),
                git: Some(git_meta(
                    "/Users/alice/code/app/.git",
                    "/Users/alice/code/app",
                    Some("code/app"),
                    "app",
                    Some("git@github.com:org/app.git"),
                )),
            },
            probe::InspectedSpace {
                label: "api".into(),
                custom: false,
                requested_cwd: "/Users/alice/code/api".into(),
                path: "/Users/alice/code/api".into(),
                relative: Some("code/api".into()),
                git: Some(git_meta(
                    "/Users/alice/code/api/.git",
                    "/Users/alice/code/api",
                    Some("code/api"),
                    "api",
                    Some("git@github.com:org/api.git"),
                )),
            },
            probe::InspectedSpace {
                label: "conflict".into(),
                custom: false,
                requested_cwd: "/Users/alice/code/conflict".into(),
                path: "/Users/alice/code/conflict".into(),
                relative: Some("code/conflict".into()),
                git: Some(git_meta(
                    "/Users/alice/code/conflict/.git",
                    "/Users/alice/code/conflict",
                    Some("code/conflict"),
                    "conflict",
                    Some("git@github.com:org/conflict.git"),
                )),
            },
            probe::InspectedSpace {
                label: "notes".into(),
                custom: true,
                requested_cwd: "/Users/alice/notes".into(),
                path: "/Users/alice/notes".into(),
                relative: Some("notes".into()),
                git: None,
            },
            probe::InspectedSpace {
                label: "scratch".into(),
                custom: false,
                requested_cwd: "/Users/alice/scratch".into(),
                path: "/Users/alice/scratch".into(),
                relative: Some("scratch".into()),
                git: None,
            },
        ],
    };
    let host_b = probe::InspectedHost {
        endpoint_id: "ssh:box".into(),
        label: "Box".into(),
        host: local_host(),
        home: "/home/alice".into(),
        spaces: Vec::new(),
    };

    let union = plan::build_union(&[host_a, host_b.clone()]);
    let jobs = plan::probe_jobs_for_host(&host_b, &union);
    assert_eq!(jobs.len(), 5);

    let probes = vec![
        probe::ProbeState::Repo {
            path: "/home/alice/code/app".into(),
            key: "/home/alice/code/app/.git".into(),
            remotes: remote("https://github.com/org/app.git"),
            worktrees: Vec::new(),
        },
        probe::ProbeState::Free {
            path: "/home/alice/code/api".into(),
        },
        probe::ProbeState::Repo {
            path: "/home/alice/code/conflict".into(),
            key: "/home/alice/code/conflict/.git".into(),
            remotes: remote("https://github.com/someone/else.git"),
            worktrees: Vec::new(),
        },
        probe::ProbeState::Dir {
            path: "/home/alice/notes".into(),
        },
        probe::ProbeState::Free {
            path: "/home/alice/scratch".into(),
        },
    ];

    let (ops, skips) = plan::classify_probes(&host_b, &union, &jobs, &probes);
    assert_eq!(ops.len(), 3);
    assert_eq!(ops[0].space_label, "app");
    assert!(matches!(ops[0].action, Action::OpenExisting));
    assert_eq!(ops[1].space_label, "api");
    assert!(matches!(ops[1].action, Action::Clone { .. }));
    assert_eq!(ops[2].space_label, "notes");
    assert!(ops[2].custom);
    assert!(matches!(ops[2].action, Action::OpenExisting));

    assert_eq!(skips.len(), 2);
    assert_eq!(skips[0].space_label, "conflict");
    assert_eq!(skips[0].reason, SkipReason::Occupied);
    assert_eq!(skips[1].space_label, "scratch");
    assert_eq!(skips[1].reason, SkipReason::MissingFolder);
}

#[test]
fn worktree_slug_and_porcelain_parser_handle_slashes_and_prunable() {
    assert_eq!(worktree::slug("feat/jmap-push", "wt"), "feat-jmap-push");
    assert_eq!(worktree::slug("...", "fallback"), "fallback");
    let porcelain = "\
worktree /home/me/code/moonmail
HEAD 1111111
branch refs/heads/main

worktree /home/me/.herdr/worktrees/moonmail/pr-418
HEAD 2222222
branch refs/heads/fix-oauth

worktree /home/me/.herdr/worktrees/moonmail/stale
HEAD 3333333
branch refs/heads/old
prunable gitdir file points to non-existent location
";
    assert_eq!(
        worktree::parse_worktree_for_branch(porcelain, "fix-oauth").as_deref(),
        Some("/home/me/.herdr/worktrees/moonmail/pr-418")
    );
    assert_eq!(worktree::parse_worktree_for_branch(porcelain, "old"), None);
}

#[test]
fn plan_requires_at_least_two_hosts() {
    let cancel = AtomicBool::new(false);
    let single = vec![HostInput {
        endpoint_id: "local".into(),
        label: "Local".into(),
        host: local_host(),
        spaces: Vec::new(),
    }];
    assert!(matches!(plan(&single, &cancel), Err(Error::TooFewHosts)));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod git_tests {
    use super::*;
    use std::{fs, path::Path, process::Command};

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    fn init_repo(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-q", "-b", "main"]);
        fs::write(dir.join("README.md"), "hello\n").unwrap();
        git(dir, &["add", "README.md"]);
        git(dir, &["commit", "-q", "-m", "initial"]);
    }

    fn host_with_home(home: &Path) -> Host {
        let mut host = local_host();
        host.env
            .push(("HOME".into(), home.to_string_lossy().into_owned()));
        host
    }

    #[test]
    fn plans_and_clones_union_across_two_simulated_hosts() {
        let root = tempfile::tempdir().unwrap();
        let home_a = root.path().join("home-a");
        let home_b = root.path().join("home-b");
        fs::create_dir_all(&home_a).unwrap();
        fs::create_dir_all(&home_b).unwrap();

        let repo_a = home_a.join("code/repo-a");
        init_repo(&repo_a);
        let wt_a = home_a.join("code/repo-a-wt");
        git(
            &repo_a,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feat",
                wt_a.to_str().unwrap(),
            ],
        );
        let shared_a = home_a.join("shared-notes");
        let only_a = home_a.join("only-a");
        fs::create_dir_all(&shared_a).unwrap();
        fs::create_dir_all(&only_a).unwrap();

        let shared_b = home_b.join("shared-notes");
        fs::create_dir_all(&shared_b).unwrap();
        let repo_b = home_b.join("code/repo-b");
        init_repo(&repo_b);

        let host_a = host_with_home(&home_a);
        let host_b = host_with_home(&home_b);
        let inputs = vec![
            HostInput {
                endpoint_id: "local".into(),
                label: "Host A".into(),
                host: host_a.clone(),
                spaces: vec![
                    OpenSpace {
                        label: "repo-a".into(),
                        custom: false,
                        cwd: repo_a.to_string_lossy().into_owned(),
                    },
                    OpenSpace {
                        label: "feat".into(),
                        custom: false,
                        cwd: wt_a.to_string_lossy().into_owned(),
                    },
                    OpenSpace {
                        label: "Notes".into(),
                        custom: true,
                        cwd: shared_a.to_string_lossy().into_owned(),
                    },
                    OpenSpace {
                        label: "only-a".into(),
                        custom: false,
                        cwd: only_a.to_string_lossy().into_owned(),
                    },
                ],
            },
            HostInput {
                endpoint_id: "ssh:b".into(),
                label: "Host B".into(),
                host: host_b.clone(),
                spaces: vec![OpenSpace {
                    label: "repo-b".into(),
                    custom: false,
                    cwd: repo_b.to_string_lossy().into_owned(),
                }],
            },
        ];

        let cancelled = AtomicBool::new(false);
        let synced = plan(&inputs, &cancelled).unwrap();
        assert!(synced.errors.is_empty(), "{:?}", synced.errors);
        assert_eq!(synced.hosts, 2);
        assert_eq!(synced.spaces, 4);
        assert_eq!(synced.clone_count(), 2);
        assert_eq!(synced.open_count(), 1);
        assert_eq!(synced.worktree_count(), 0);
        assert_eq!(synced.skipped.len(), 1);
        assert_eq!(synced.skipped[0].space_label, "only-a");
        assert_eq!(synced.skipped[0].reason, SkipReason::MissingFolder);

        let hosts = host_map(&inputs);
        for op in &synced.operations {
            let destination = &hosts[&op.endpoint_id];
            materialize_operation(op, destination, &cancelled).unwrap();
        }
        assert!(home_b.join("code/repo-a/README.md").is_file());
        assert!(home_a.join("code/repo-b/README.md").is_file());
    }

    #[test]
    fn plan_with_worktrees_and_plan_project_sync_moonmail_worktrees_including_unpushed_and_dirty() {
        let root = tempfile::tempdir().unwrap();
        let home_studio = root.path().join("studio");
        let home_laptop = root.path().join("laptop");
        fs::create_dir_all(&home_studio).unwrap();
        fs::create_dir_all(&home_laptop).unwrap();

        // Studio has moonmail + 2 linked worktrees (one dirty, one with a unique
        // unpushed commit) AND an unrelated repo `other`.
        let moonmail = home_studio.join("code/moonmail");
        init_repo(&moonmail);
        let wt_oauth = home_studio.join(".herdr/worktrees/moonmail/fix-oauth");
        fs::create_dir_all(wt_oauth.parent().unwrap()).unwrap();
        git(
            &moonmail,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "fix-oauth",
                wt_oauth.to_str().unwrap(),
            ],
        );
        fs::write(wt_oauth.join("oauth.rs"), "pub fn refresh() {}\n").unwrap();
        git(&wt_oauth, &["add", "oauth.rs"]);
        git(&wt_oauth, &["commit", "-q", "-m", "fix oauth"]);

        let wt_push = home_studio.join(".herdr/worktrees/moonmail/feat-push");
        git(
            &moonmail,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feat-push",
                wt_push.to_str().unwrap(),
            ],
        );
        fs::write(wt_push.join("push.rs"), "pub fn push() {}\n").unwrap();
        git(&wt_push, &["add", "push.rs"]);
        git(&wt_push, &["commit", "-q", "-m", "feat push"]);
        // Uncommitted edit on studio: should flag dirty_on_source without breaking sync.
        fs::write(wt_push.join("scratch.tmp"), "wip\n").unwrap();

        let other = home_studio.join("code/other");
        init_repo(&other);

        let studio = HostInput {
            endpoint_id: "ssh:studio".into(),
            label: "studio".into(),
            host: host_with_home(&home_studio),
            spaces: vec![
                OpenSpace {
                    label: "moonmail".into(),
                    custom: false,
                    cwd: moonmail.to_string_lossy().into_owned(),
                },
                OpenSpace {
                    label: "fix-oauth".into(),
                    custom: false,
                    cwd: wt_oauth.to_string_lossy().into_owned(),
                },
                OpenSpace {
                    label: "feat-push".into(),
                    custom: false,
                    cwd: wt_push.to_string_lossy().into_owned(),
                },
                OpenSpace {
                    label: "other".into(),
                    custom: false,
                    cwd: other.to_string_lossy().into_owned(),
                },
            ],
        };
        let laptop = HostInput {
            endpoint_id: "local".into(),
            label: "MacBook Pro".into(),
            host: host_with_home(&home_laptop),
            spaces: Vec::new(),
        };

        let cancelled = AtomicBool::new(false);

        // 1. Scoped single-project sync: only moonmail + its 2 worktrees (never `other`!).
        let project_plan =
            plan_project(&studio, &laptop, &moonmail.to_string_lossy(), &cancelled).unwrap();
        assert_eq!(project_plan.clone_count(), 1);
        assert_eq!(project_plan.worktree_count(), 2);
        assert_eq!(project_plan.dirty_worktree_count(), 1);
        assert_eq!(project_plan.operations.len(), 3);
        // Main repo clone must come strictly before its linked worktrees.
        assert!(matches!(
            project_plan.operations[0].action,
            Action::Clone { .. }
        ));
        assert!(matches!(
            project_plan.operations[1].action,
            Action::CreateWorktree { .. }
        ));

        // Execute all 3 operations onto laptop.
        let mut materialized = Vec::new();
        for op in &project_plan.operations {
            let path = materialize_operation(op, &laptop.host, &cancelled).unwrap();
            materialized.push(path);
        }
        assert!(home_laptop.join("code/moonmail/README.md").is_file());
        assert!(!home_laptop.join("code/other").exists());
        // Both linked worktrees exist on laptop with their committed files!
        assert!(Path::new(&materialized[1]).join("oauth.rs").is_file());
        assert!(Path::new(&materialized[2]).join("push.rs").is_file());
        // Uncommitted scratch file on studio was NOT copied, and studio is untouched.
        assert!(!Path::new(&materialized[2]).join("scratch.tmp").exists());
        assert!(wt_push.join("scratch.tmp").is_file());

        // 2. Union sync with include_worktrees=true once laptop has moonmail + worktrees
        // already on disk (but not open yet): detects existing repo + existing worktrees
        // as OpenExisting, and clones `other`!
        let union_plan = plan_with_options(
            &[studio, laptop],
            SyncOptions {
                include_worktrees: true,
            },
            &cancelled,
        )
        .unwrap();
        assert_eq!(union_plan.clone_count(), 1); // only `other` needs cloning
        assert_eq!(union_plan.worktree_count(), 0); // existing worktrees on disk become OpenExisting!
        assert_eq!(union_plan.open_count(), 3); // moonmail + 2 existing worktrees
    }
}
