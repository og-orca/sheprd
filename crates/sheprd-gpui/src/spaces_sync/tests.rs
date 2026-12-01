#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::{
    cli::{
        LaunchMode, LaunchOptions,
        control::{ControlCommand, HostCommand},
    },
    control::protocol::hosts::HostOp,
    sidebar::layout_tests::fixture_window,
    state::ConnectionStatus,
    window::MockPeer,
};
use sheprd_client::protocol::{
    AgentStatus, ClientShellSnapshot, ClientShellWorkspace, ClientShellWorktree,
};
use std::sync::Arc;

fn workspace(id: &str, label: &str, cwd: &str, linked: bool) -> ClientShellWorkspace {
    ClientShellWorkspace {
        workspace_id: id.into(),
        active_tab_id: format!("tab-{id}"),
        new_workspace_cwd: cwd.into(),
        number: 1,
        label: label.into(),
        custom_label: false,
        branch: Some("main".into()),
        git_ahead_behind: None,
        tokens: Vec::new(),
        worktree: Some(ClientShellWorktree {
            key: format!("{cwd}/.git"),
            label: label.into(),
            is_linked_worktree: linked,
        }),
        focused: false,
        agent_status: AgentStatus::Idle,
    }
}

fn snapshot(boot: &str, workspaces: Vec<ClientShellWorkspace>) -> Arc<ClientShellSnapshot> {
    Arc::new(ClientShellSnapshot {
        boot_id: boot.into(),
        revision: 1,
        config_diagnostic: None,
        product_announcement: None,
        update_available: None,
        update_install_command: String::new(),
        server_keybindings_toml: None,
        latest_release_notes_available: false,
        integration_updates_available: false,
        worktree_directory: String::new(),
        release_notes: None,
        focused_workspace_id: workspaces.first().map(|w| w.workspace_id.clone()),
        focused_tab_id: None,
        focused_pane_id: None,
        tab_bar_right: Vec::new(),
        tab_bar_right_separator: String::new(),
        agent_view_label: None,
        agent_order: Vec::new(),
        workspaces,
        tabs: Vec::new(),
        panes: Vec::new(),
        agents: Vec::new(),
        commands: Vec::new(),
    })
}

fn ssh_endpoint(
    id: &str,
    label: &str,
    enabled: bool,
    peer: &MockPeer,
    workspaces: Vec<ClientShellWorkspace>,
) -> crate::endpoint::Endpoint {
    let mut ssh = crate::endpoint::Endpoint::new(
        id.into(),
        label.into(),
        sheprd_client::ConnectTarget::Ssh {
            target: label.into(),
            session: "main".into(),
        },
        enabled,
    );
    ssh.live.status = ConnectionStatus::Connected;
    ssh.live.snapshot = Some(snapshot(&format!("boot-{label}"), workspaces));
    ssh.connection.handle = Some(peer.client.handle.clone());
    ssh
}

#[gpui::test]
fn fewer_than_two_connected_hosts_flashes_instead_of_opening(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(!view.open_sync_spaces(window, cx));
            assert_eq!(view.menu.page, None);
            assert!(view.spaces_sync.is_none());
            assert_eq!(
                view.flash.as_ref().map(|(flash, _)| flash),
                Some(&Flash::warning(fl!("sync-spaces-need-hosts")))
            );
        });
    });
}

#[gpui::test]
fn sync_space_hosts_respects_include_worktrees_and_skips_paused_hosts(
    cx: &mut gpui::TestAppContext,
) {
    let local_peer = MockPeer::new();
    let remote_peer = MockPeer::new();
    let paused_peer = MockPeer::new();
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.live.status = ConnectionStatus::Connected;
            view.live.snapshot = Some(snapshot(
                "boot-local",
                vec![
                    workspace("w1", "app", "/Users/me/code/app", false),
                    workspace("w2", "feat", "/Users/me/code/app-feat", true),
                ],
            ));
            view.endpoints[0].connection.handle = Some(local_peer.client.handle.clone());
            view.endpoints.push(ssh_endpoint(
                "ssh:box",
                "Box",
                true,
                &remote_peer,
                vec![workspace("w3", "api", "/home/me/code/api", false)],
            ));
            view.endpoints.push(ssh_endpoint(
                "ssh:paused",
                "Paused",
                false,
                &paused_peer,
                vec![workspace("w4", "ignored", "/home/me/ignored", false)],
            ));

            // Default excludes linked worktrees.
            let hosts = view.sync_space_hosts();
            assert_eq!(hosts.len(), 2);
            assert_eq!(hosts[0].spaces.len(), 1);
            assert_eq!(hosts[0].spaces[0].cwd, "/Users/me/code/app");

            // Enabling linked worktrees includes the linked checkout's own cwd.
            let with_wt = view.sync_space_hosts_with(true);
            assert_eq!(with_wt.len(), 2);
            assert_eq!(with_wt[0].spaces.len(), 2);
            assert_eq!(with_wt[0].spaces[1].cwd, "/Users/me/code/app-feat");
        });
    });
}

#[gpui::test]
fn open_sync_project_prompts_when_multiple_destinations_exist(cx: &mut gpui::TestAppContext) {
    let local_peer = MockPeer::new();
    let studio_peer = MockPeer::new();
    let linux_peer = MockPeer::new();
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.status = ConnectionStatus::Connected;
            view.live.snapshot = Some(snapshot("boot-local", Vec::new()));
            view.endpoints[0].connection.handle = Some(local_peer.client.handle.clone());
            view.endpoints.push(ssh_endpoint(
                "ssh:studio",
                "studio",
                true,
                &studio_peer,
                vec![workspace(
                    "w1",
                    "moonmail",
                    "/Users/me/code/moonmail",
                    false,
                )],
            ));
            view.endpoints.push(ssh_endpoint(
                "ssh:linux",
                "linux-box",
                true,
                &linux_peer,
                Vec::new(),
            ));

            assert!(view.open_sync_project(
                "ssh:studio",
                "moonmail".into(),
                "/Users/me/code/moonmail".into(),
                None,
                window,
                cx,
            ));
            assert_eq!(view.menu.page, Some(Page::SyncSpaces));
            let sync = view.spaces_sync.as_ref().unwrap();
            assert!(matches!(
                &sync.stage,
                Stage::ChoosingHost { candidates, selected: 0 } if candidates.len() == 2
            ));
        });
    });
}

#[gpui::test]
fn open_synced_space_keeps_herdr_2_workspace_and_deduplicates(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.config.herdr_2_terminals = true;
            let op = PlannedOp {
                endpoint_id: view.endpoints[0].id.clone(),
                host_label: view.endpoints[0].label.clone(),
                space_label: "Notes".into(),
                repo_label: None,
                custom: true,
                path: "/tmp/sheprd-sync-test-notes".into(),
                action: Action::OpenExisting,
            };
            assert!(view.open_synced_space(&op, &op.path, cx));
            let ep_scope = scope(&view.endpoints[0]);
            let kept_count = cx
                .global::<Store>()
                .kept_workspaces(&ep_scope)
                .filter(|w| w.cwd == "/tmp/sheprd-sync-test-notes")
                .count();
            assert_eq!(kept_count, 1);

            assert!(view.open_synced_space(&op, &op.path, cx));
            let kept_count = cx
                .global::<Store>()
                .kept_workspaces(&ep_scope)
                .filter(|w| w.cwd == "/tmp/sheprd-sync-test-notes")
                .count();
            assert_eq!(kept_count, 1);
        });
    });
}

#[gpui::test]
fn poll_ready_and_finish_transitions_dialog_and_shows_flash(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let (sender, receiver) = mpsc::channel();
            view.spaces_sync = Some(SpacesSync {
                scope: SyncScope::AllHosts {
                    include_worktrees: false,
                },
                stage: Stage::Scanning { hosts: 2 },
                hosts: HashMap::new(),
                cancelled: Arc::new(AtomicBool::new(false)),
                events: receiver,
            });
            view.menu.page = Some(Page::SyncSpaces);

            sender
                .send(Event::Planned(Ok(Plan {
                    hosts: 2,
                    spaces: 1,
                    operations: vec![PlannedOp {
                        endpoint_id: "ssh:box".into(),
                        host_label: "Box".into(),
                        space_label: "app".into(),
                        repo_label: None,
                        custom: false,
                        path: "/home/me/code/app".into(),
                        action: Action::OpenExisting,
                    }],
                    skipped: Vec::new(),
                    errors: Vec::new(),
                })))
                .unwrap();

            view.poll_spaces_sync(window, cx);
            assert!(matches!(
                view.spaces_sync.as_ref().map(|s| &s.stage),
                Some(Stage::Ready(plan)) if plan.operations.len() == 1
            ));

            view.hide_sync_spaces(window, cx);
            assert!(view.spaces_sync.is_none());
            assert_eq!(view.menu.page, None);
        });
    });
}

#[test]
fn cli_parses_sync_spaces_and_sync_project_and_protocol_round_trips() {
    let parsed = LaunchOptions::parse(["host", "sync-spaces"]).unwrap();
    let LaunchMode::Control(invocation) = parsed.mode else {
        panic!("expected control invocation");
    };
    assert_eq!(
        invocation.command,
        ControlCommand::Host(HostCommand::SyncSpaces {
            include_worktrees: false,
        })
    );

    let parsed_wt = LaunchOptions::parse(["host", "sync-spaces", "--worktrees"]).unwrap();
    let LaunchMode::Control(invocation) = parsed_wt.mode else {
        panic!("expected control invocation");
    };
    assert_eq!(
        invocation.command,
        ControlCommand::Host(HostCommand::SyncSpaces {
            include_worktrees: true,
        })
    );

    let parsed_proj = LaunchOptions::parse(["host", "sync-project", "--to", "local"]).unwrap();
    let LaunchMode::Control(invocation) = parsed_proj.mode else {
        panic!("expected control invocation");
    };
    assert_eq!(
        invocation.command,
        ControlCommand::Host(HostCommand::SyncProject {
            to: Some("local".into()),
        })
    );

    for op in [
        HostOp::SyncSpaces {
            include_worktrees: true,
        },
        HostOp::SyncProject {
            to: Some("local".into()),
        },
    ] {
        let encoded = serde_json::to_string(&op).unwrap();
        let decoded: HostOp = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, op);
    }
}
