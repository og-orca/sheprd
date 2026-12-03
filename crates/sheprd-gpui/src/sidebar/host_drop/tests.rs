#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::{
    endpoint::Endpoint,
    sidebar::layout_tests::{SidebarFixture, fixture_window, full_draw},
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use gpui::Modifiers;
use gpui::{
    AppContext, ExternalPaths, FileDropEvent, TestAppContext, VisualTestContext, point, px, size,
};
use sheprd_client::ConnectTarget;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::sync::atomic::AtomicBool;

fn remote_endpoint(
    template: &SheprdWindow,
    id: &str,
    label: &str,
    connected: bool,
    enabled: bool,
) -> Endpoint {
    let mut ep = Endpoint::new(
        id.into(),
        label.into(),
        ConnectTarget::Ssh {
            target: format!("user@{id}.example"),
            session: "default".into(),
        },
        enabled,
    );
    if connected {
        ep.live.status = crate::state::ConnectionStatus::Connected;
        ep.live.snapshot = template.live.snapshot.clone();
        let snapshot = Arc::make_mut(ep.live.snapshot.as_mut().unwrap());
        let base = snapshot.workspaces[0].clone();
        snapshot.workspaces = (1..=4)
            .map(|idx| {
                let mut ws = base.clone();
                ws.workspace_id = format!("ws-{idx}");
                ws.label = format!("tree-{idx}");
                ws.new_workspace_cwd = format!("/home/user/code/tree-{idx}");
                ws
            })
            .collect();
    }
    ep
}

fn open_multi_host(
    cx: &mut TestAppContext,
) -> (gpui::Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut win = fixture_window(window, cx);
            // Collapse Local's 40 fixture workspaces so remote hosts sit inside
            // the test viewport for real pointer hit-testing.
            win.endpoints[0].collapsed = true;
            let build = remote_endpoint(&win, "build-box", "build-box", true, true);
            let paused = remote_endpoint(&win, "paused-box", "paused-box", false, false);
            win.endpoints.push(build);
            win.endpoints.push(paused);
            win
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    (view, cx)
}

#[gpui::test]
fn dragging_over_sidebar_shows_d2_remote_drop_cards_and_hides_local(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // At rest, no host drop zones are shown.
    assert!(cx.debug_bounds("host-drop-zones").is_none());

    // Enter an OS file drag over the sidebar.
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    let over_sidebar = point(sidebar.origin.x + px(20.), sidebar.origin.y + px(40.));
    cx.simulate_event(FileDropEvent::Entered {
        position: over_sidebar,
        paths: ExternalPaths(vec![PathBuf::from("/tmp/screenshot.png")].into()),
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // D2 drop zones replace the list, Local is hidden, and remote hosts appear.
    // On Linux/macOS, worktree pills are capped at MAX_WORKTREE_PILLS (3 of 4);
    // on Windows, SSH delivery is unsupported so the card stays disabled without pills.
    assert!(cx.debug_bounds("host-drop-zones").is_some());
    assert!(cx.debug_bounds("host-drop-card-local").is_none());
    assert!(cx.debug_bounds("host-drop-card-build-box").is_some());
    assert!(cx.debug_bounds("host-drop-card-paused-box").is_some());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        assert!(cx.debug_bounds("host-drop-ws-build-box-ws-1").is_some());
        assert!(cx.debug_bounds("host-drop-ws-build-box-ws-3").is_some());
        assert!(cx.debug_bounds("host-drop-ws-build-box-ws-4").is_none());
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        assert!(cx.debug_bounds("host-drop-ws-build-box-ws-1").is_none());
    }

    // Exiting the drag restores the normal sidebar immediately.
    cx.simulate_event(FileDropEvent::Exited);
    view.update(cx, |view, cx| view.poll_host_drops(cx));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("host-drop-zones").is_none());
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[gpui::test]
fn unsupported_platform_refuses_to_start_host_drop(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    let key = DropRowKey::Host("build-box".into());

    view.update(cx, |view, cx| {
        view.start_host_drop_with(
            HostDropTarget::Host {
                endpoint_id: "build-box".into(),
            },
            vec![PathBuf::from("C:\\temp\\config.toml")],
            |_, _, _, _, _| panic!("delivery worker must not start on unsupported platforms"),
            cx,
        );
    });
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert!(!view.host_drops.any_running());
        assert!(view.host_drops.job(&key).is_none());
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn host_drop_completes_renders_inline_controls_and_copies_path(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    let key = DropRowKey::Host("build-box".into());

    view.update(cx, |view, cx| {
        view.start_host_drop_with(
            HostDropTarget::Host {
                endpoint_id: "build-box".into(),
            },
            vec![PathBuf::from("/tmp/config.toml")],
            |_, _, dest, _, progress| {
                assert_eq!(dest, &DeliveryDestination::Inbox);
                progress(50, 100);
                progress(100, 100);
                Ok(vec!["/home/user/sheprd-inbox/config (2).toml".into()])
            },
            cx,
        );
    });

    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.host_drops.any_running());
        match &view.host_drops.job(&key).unwrap().phase {
            DropPhase::Done {
                remote_paths,
                copied,
            } => {
                assert_eq!(remote_paths, &["/home/user/sheprd-inbox/config (2).toml"]);
                assert!(!copied);
            }
            _ => panic!("expected Done phase"),
        }
    });

    // Clicking the inline Copy path button writes the shell-escaped path to clipboard.
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("inline-drop-bg-host-build-box").is_some());
    let copy_btn = cx
        .debug_bounds("inline-drop-copy-host-build-box")
        .expect("Copy path chip rendered on host header");
    cx.simulate_click(copy_btn.center(), Modifiers::default());
    cx.run_until_parked();
    let clip = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(
        clip.as_deref(),
        Some("/home/user/sheprd-inbox/config\\ \\(2\\).toml")
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn worktree_drop_uses_checkout_directory_and_cancel_stops_job(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    let saw_dir = Arc::new(AtomicBool::new(false));
    let worker_dir = saw_dir.clone();

    let target = HostDropTarget::Workspace {
        endpoint_id: "build-box".into(),
        workspace_id: "ws-1".into(),
        path: "/home/user/code/tree-1".into(),
    };
    let key = target.row_key();

    view.update(cx, |view, cx| {
        view.start_host_drop_with(
            target.clone(),
            vec![PathBuf::from("/tmp/.env.local")],
            move |_, _, dest, _, _| {
                if dest == &DeliveryDestination::Directory("/home/user/code/tree-1".into()) {
                    worker_dir.store(true, Ordering::Release);
                }
                Ok(vec!["/home/user/code/tree-1/.env.local".into()])
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(saw_dir.load(Ordering::Acquire));

    // Seed an in-flight job on the same worktree row and cancel it via the real inline button.
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancelled.clone();
    view.update(cx, |view, cx| {
        view.host_drops.jobs.insert(
            key.clone(),
            DropJob {
                target,
                remaining_paths: vec![PathBuf::from("/tmp/big.bin")],
                delivered_paths: Vec::new(),
                phase: DropPhase::Running {
                    cancelled: worker_cancel,
                    sent: Arc::new(AtomicU64::new(40)),
                    total: Arc::new(AtomicU64::new(100)),
                    shown: (40, 100),
                },
            },
        );
        cx.notify();
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("inline-drop-bg-ws-build-box-ws-1")
            .is_some()
    );
    let cancel_btn = cx
        .debug_bounds("inline-drop-cancel-ws-build-box-ws-1")
        .expect("Cancel chip rendered on worktree row");
    cx.simulate_click(cancel_btn.center(), Modifiers::default());
    cx.run_until_parked();

    assert!(cancelled.load(Ordering::Acquire));
    view.read_with(cx, |view, _| {
        assert!(view.host_drops.job(&key).is_none());
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn failed_drop_shows_retry_and_dismiss_clears_row(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    let key = DropRowKey::Host("build-box".into());

    view.update(cx, |view, cx| {
        view.start_host_drop_with(
            HostDropTarget::Host {
                endpoint_id: "build-box".into(),
            },
            vec![PathBuf::from("/tmp/broken.bin")],
            |_, _, _, _, _| {
                Err(crate::core_terminals::files::DeliverFailure::none(
                    sheprd_client::Error::UploadTimeout,
                ))
            },
            cx,
        );
    });
    cx.run_until_parked();

    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("inline-drop-retry-host-build-box")
            .is_some()
    );
    let dismiss = cx
        .debug_bounds("inline-drop-dismiss-host-build-box")
        .expect("Dismiss chip rendered on failed host header");
    cx.simulate_click(dismiss.center(), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.host_drops.job(&key).is_none());
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn retry_sends_only_unfinished_paths_and_merges_delivered_prefix(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    let key = DropRowKey::Host("build-box".into());

    view.update(cx, |view, cx| {
        view.start_host_drop_with(
            HostDropTarget::Host {
                endpoint_id: "build-box".into(),
            },
            vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")],
            |_, paths, _, _, _| {
                assert_eq!(paths.len(), 2);
                Err(crate::core_terminals::files::DeliverFailure {
                    delivered: vec!["/home/user/sheprd-inbox/a.txt".into()],
                    error: Box::new(sheprd_client::Error::UploadTimeout.into()),
                })
            },
            cx,
        );
    });
    cx.run_until_parked();

    let seen_retry_paths = Arc::new(std::sync::Mutex::new(Vec::<PathBuf>::new()));
    let capture = seen_retry_paths.clone();
    view.update(cx, |view, cx| {
        view.retry_host_drop_with(
            &key,
            move |_, paths, _, _, _| {
                *capture.lock().unwrap() = paths.to_vec();
                Ok(vec!["/home/user/sheprd-inbox/b.txt".into()])
            },
            cx,
        );
    });
    cx.run_until_parked();

    assert_eq!(
        *seen_retry_paths.lock().unwrap(),
        vec![PathBuf::from("/tmp/b.txt")]
    );
    view.read_with(cx, |view, _| {
        match &view.host_drops.job(&key).unwrap().phase {
            DropPhase::Done { remote_paths, .. } => {
                assert_eq!(
                    remote_paths,
                    &[
                        "/home/user/sheprd-inbox/a.txt",
                        "/home/user/sheprd-inbox/b.txt"
                    ]
                );
            }
            _ => panic!("expected Done phase after retry"),
        }
    });
}

#[gpui::test]
fn copy_path_refuses_to_write_unescaped_paths_when_quoting_fails(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    let key = DropRowKey::Host("build-box".into());
    // Exceed 64 KiB quoting limit with shell metacharacters in every path.
    let hostile = format!("/home/user/sheprd-inbox/{};$(id)", "a".repeat(500));
    let many_paths = vec![hostile; 200];

    view.update(cx, |view, cx| {
        view.host_drops.jobs.insert(
            key.clone(),
            DropJob {
                target: HostDropTarget::Host {
                    endpoint_id: "build-box".into(),
                },
                remaining_paths: Vec::new(),
                delivered_paths: Vec::new(),
                phase: DropPhase::Done {
                    remote_paths: many_paths,
                    copied: false,
                },
            },
        );
        view.copy_host_drop_path(&key, cx);
    });

    assert!(cx.read_from_clipboard().is_none());
    view.read_with(cx, |view, _| {
        match &view.host_drops.job(&key).unwrap().phase {
            DropPhase::Done { copied, .. } => assert!(!copied),
            _ => panic!("expected Done phase"),
        }
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn dropping_from_collapsed_rail_expands_sidebar_to_show_controls(cx: &mut TestAppContext) {
    let (view, cx) = open_multi_host(cx);
    view.update(cx, |view, cx| {
        view.sidebar_visible = false;
        cx.notify();
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert_eq!(view.sidebar_mode(), crate::sidebar::SidebarMode::Rail);
    });

    view.update(cx, |view, cx| {
        view.start_host_drop_with(
            HostDropTarget::Host {
                endpoint_id: "build-box".into(),
            },
            vec![PathBuf::from("/tmp/from-rail.txt")],
            |_, _, _, _, _| Ok(vec!["/home/user/sheprd-inbox/from-rail.txt".into()]),
            cx,
        );
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    view.read_with(cx, |view, _| {
        assert_eq!(view.sidebar_mode(), crate::sidebar::SidebarMode::Expanded);
    });
    assert!(cx.debug_bounds("inline-drop-copy-host-build-box").is_some());
}
