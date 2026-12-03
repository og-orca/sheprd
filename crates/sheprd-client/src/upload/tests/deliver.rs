use super::*;
use std::os::unix::{fs::PermissionsExt, net::UnixStream};

fn local_shell(home: &Path, script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.env("HOME", home).args(["-c", script]);
    cmd
}

#[test]
fn split_keep_both_handles_extensions_dotfiles_and_dirs() {
    assert_eq!(split_keep_both("config.toml", false), ("config", ".toml"));
    assert_eq!(split_keep_both(".env.local", false), (".env", ".local"));
    assert_eq!(split_keep_both(".env", false), (".env", ""));
    assert_eq!(split_keep_both("Makefile", false), ("Makefile", ""));
    assert_eq!(split_keep_both("dump.tar.zst", false), ("dump", ".tar.zst"));
    assert_eq!(split_keep_both("v1.0", true), ("v1.0", ""));
}

#[test]
fn delivers_file_to_inbox_and_keeps_both_on_collision() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let file = src.path().join("config.toml");
    fs::write(&file, b"version = 1\n").unwrap();

    let cancelled = AtomicBool::new(false);
    let mut progress = Vec::new();
    let first = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Inbox,
        &cancelled,
        |sent, total| progress.push((sent, total)),
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(first.len(), 1);
    assert!(first[0].ends_with("/sheprd-inbox/config.toml"), "{first:?}");
    assert_eq!(fs::read(&first[0]).unwrap(), b"version = 1\n");
    assert_eq!(progress.last(), Some(&(12, 12)));

    // Second drop of the same filename must auto-rename without clobbering.
    fs::write(&file, b"version = 2\n").unwrap();
    let second = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(second.len(), 1);
    assert!(
        second[0].ends_with("/sheprd-inbox/config (2).toml"),
        "{second:?}"
    );
    assert_eq!(fs::read(&first[0]).unwrap(), b"version = 1\n");
    assert_eq!(fs::read(&second[0]).unwrap(), b"version = 2\n");

    // No .sheprd-part temp files left behind.
    let inbox = home.path().join("sheprd-inbox");
    for entry in fs::read_dir(&inbox).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(".sheprd-part"), "leftover {name}");
    }
}

#[test]
fn dotfile_uses_private_permissions_and_explicit_directory() {
    let src = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let env_file = src.path().join(".env.local");
    fs::write(&env_file, b"SECRET=1\n").unwrap();

    let cancelled = AtomicBool::new(false);
    let delivered = deliver_to_host_with(
        std::slice::from_ref(&env_file),
        &DeliveryDestination::Directory(worktree.path().to_string_lossy().into_owned()),
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(delivered.len(), 1);
    assert!(delivered[0].ends_with("/.env.local"), "{delivered:?}");
    let mode = fs::metadata(&delivered[0]).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn delivers_directory_recursively_and_auto_renames_duplicate() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let folder = src.path().join("dataset");
    fs::create_dir_all(folder.join("sub")).unwrap();
    fs::write(folder.join("a.txt"), b"alpha").unwrap();
    fs::write(folder.join("sub/b.bin"), b"beta1234").unwrap();

    let cancelled = AtomicBool::new(false);
    let first = deliver_to_host_with(
        std::slice::from_ref(&folder),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(first.len(), 1);
    assert!(first[0].ends_with("/sheprd-inbox/dataset"), "{first:?}");
    assert_eq!(
        fs::read(Path::new(&first[0]).join("a.txt")).unwrap(),
        b"alpha"
    );
    assert_eq!(
        fs::read(Path::new(&first[0]).join("sub/b.bin")).unwrap(),
        b"beta1234"
    );

    let second = deliver_to_host_with(
        std::slice::from_ref(&folder),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert!(
        second[0].ends_with("/sheprd-inbox/dataset (2)"),
        "{second:?}"
    );
    assert_eq!(
        fs::read(Path::new(&second[0]).join("sub/b.bin")).unwrap(),
        b"beta1234"
    );
}

#[test]
fn rejects_invalid_destination_and_cancelled_delivery() {
    let src = tempfile::tempdir().unwrap();
    let file = src.path().join("note.txt");
    fs::write(&file, b"hello").unwrap();

    let cancelled = AtomicBool::new(false);
    let bad_dir = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Directory("bad\npath".into()),
        &cancelled,
        |_, _| {},
        |_| unreachable!("must fail before spawning"),
    );
    assert!(matches!(
        bad_dir,
        Err(DeliveryError {
            delivered,
            source: Error::UploadName
        }) if delivered.is_empty()
    ));

    cancelled.store(true, std::sync::atomic::Ordering::Release);
    let stopped = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |_| unreachable!("must fail before spawning"),
    );
    assert!(matches!(
        stopped,
        Err(DeliveryError {
            delivered,
            source: Error::UploadCancelled
        }) if delivered.is_empty()
    ));
}

#[test]
fn file_never_lands_inside_existing_directory_or_symlink_to_directory() {
    let src = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let incoming = src.path().join("config.toml");
    fs::write(&incoming, b"payload").unwrap();

    // Occupy slot 1 with a real directory and slot 2 with a symlink to a directory.
    let existing_dir = dest.path().join("config.toml");
    let link_target = dest.path().join("real_target");
    fs::create_dir(&existing_dir).unwrap();
    fs::create_dir(&link_target).unwrap();
    std::os::unix::fs::symlink(&link_target, dest.path().join("config (2).toml")).unwrap();

    let cancelled = AtomicBool::new(false);
    let delivered = deliver_to_host_with(
        std::slice::from_ref(&incoming),
        &DeliveryDestination::Directory(dest.path().to_string_lossy().into_owned()),
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();

    assert_eq!(delivered.len(), 1);
    assert!(
        delivered[0].ends_with("/config (3).toml"),
        "expected slot 3, got {delivered:?}"
    );
    assert_eq!(fs::read(&delivered[0]).unwrap(), b"payload");
    assert_eq!(fs::read_dir(&existing_dir).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&link_target).unwrap().count(), 0);
}

#[test]
fn refuses_file_publish_without_atomic_hardlink_instead_of_racy_rename() {
    let src = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let no_link_bin = tempfile::tempdir().unwrap();
    let incoming = src.path().join("note.txt");
    fs::write(&incoming, b"fresh").unwrap();
    fs::write(dest.path().join("note.txt"), b"keep-1").unwrap();

    // Build a PATH that has standard utilities plus a stub `ln` that fails on
    // `-T` and intentionally omits `link`, simulating a host/FS without atomic hardlinks.
    for tool in ["cat", "chmod", "mktemp", "rm", "tr", "wc", "mkdir"] {
        for dir in ["/bin", "/usr/bin"] {
            let candidate = Path::new(dir).join(tool);
            if candidate.exists() {
                std::os::unix::fs::symlink(&candidate, no_link_bin.path().join(tool)).unwrap();
                break;
            }
        }
    }
    let stub_ln = no_link_bin.path().join("ln");
    fs::write(&stub_ln, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&stub_ln, fs::Permissions::from_mode(0o755)).unwrap();

    let cancelled = AtomicBool::new(false);
    let result = deliver_to_host_with(
        std::slice::from_ref(&incoming),
        &DeliveryDestination::Directory(dest.path().to_string_lossy().into_owned()),
        &cancelled,
        |_, _| {},
        |script| {
            let mut cmd = local_shell(home.path(), script);
            cmd.env("PATH", no_link_bin.path());
            Ok(cmd)
        },
    );

    assert!(
        result.is_err(),
        "must fail instead of falling back to racy rename"
    );
    assert_eq!(fs::read(dest.path().join("note.txt")).unwrap(), b"keep-1");
    for entry in fs::read_dir(dest.path()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(".sheprd-part"), "leftover {name}");
    }
}

#[test]
fn file_named_publish_lock_does_not_block_later_folder_drops() {
    let src = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let lock_file = src.path().join(".sheprd-publish.lock");
    fs::write(&lock_file, b"just a user file").unwrap();
    let folder = src.path().join("assets");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("logo.txt"), b"ok").unwrap();

    let cancelled = AtomicBool::new(false);
    let dest_dir = DeliveryDestination::Directory(dest.path().to_string_lossy().into_owned());
    let first = deliver_to_host_with(
        std::slice::from_ref(&lock_file),
        &dest_dir,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert!(first[0].ends_with("/.sheprd-publish.lock"));

    let second = deliver_to_host_with(
        std::slice::from_ref(&folder),
        &dest_dir,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert!(second[0].ends_with("/assets"));
    assert_eq!(
        fs::read(Path::new(&second[0]).join("logo.txt")).unwrap(),
        b"ok"
    );
    assert_eq!(
        fs::read(dest.path().join(".sheprd-publish.lock")).unwrap(),
        b"just a user file"
    );
}

#[test]
fn folder_delivery_falls_back_to_tmpdir_lock_when_home_is_readonly() {
    let src = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let folder = src.path().join("bundle");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("item.txt"), b"ok").unwrap();

    // Readable but non-writable HOME: creating `$HOME/.cache/sheprd/locks` must
    // fail and cleanly fall back to `$TMPDIR`.
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o555)).unwrap();

    let cancelled = AtomicBool::new(false);
    let result = deliver_to_host_with(
        std::slice::from_ref(&folder),
        &DeliveryDestination::Directory(dest.path().to_string_lossy().into_owned()),
        &cancelled,
        |_, _| {},
        |script| {
            let mut cmd = local_shell(home.path(), script);
            cmd.env("TMPDIR", tmp.path());
            Ok(cmd)
        },
    );
    // Restore permissions before asserting so tempdir cleanup always succeeds.
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o755)).unwrap();

    let delivered = result.unwrap();
    assert_eq!(delivered.len(), 1);
    assert!(delivered[0].ends_with("/bundle"));
    assert_eq!(
        fs::read(Path::new(&delivered[0]).join("item.txt")).unwrap(),
        b"ok"
    );
}

#[test]
fn private_folders_and_files_preserve_restrictive_permissions_and_inbox_is_private() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let shared_dir = tempfile::tempdir().unwrap();
    fs::set_permissions(shared_dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

    let private_dir = src.path().join("secrets");
    fs::create_dir(&private_dir).unwrap();
    fs::write(private_dir.join("token.txt"), b"top-secret").unwrap();
    fs::set_permissions(
        private_dir.join("token.txt"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    fs::set_permissions(&private_dir, fs::Permissions::from_mode(0o700)).unwrap();

    let private_file = src.path().join("key.pem");
    fs::write(&private_file, b"PRIVATE KEY").unwrap();
    fs::set_permissions(&private_file, fs::Permissions::from_mode(0o600)).unwrap();

    let normal_file = src.path().join("readme.txt");
    fs::write(&normal_file, b"hello").unwrap();
    fs::set_permissions(&normal_file, fs::Permissions::from_mode(0o644)).unwrap();

    let cancelled = AtomicBool::new(false);
    let inbox_delivered = deliver_to_host_with(
        &[private_dir.clone(), private_file, normal_file],
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();

    let inbox_mode = fs::metadata(home.path().join("sheprd-inbox"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(inbox_mode, 0o700, "newly created inbox must be 0700");
    assert_eq!(
        fs::metadata(&inbox_delivered[0])
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700,
        "0700 local folder must stay 0700 in inbox"
    );
    assert_eq!(
        fs::metadata(&inbox_delivered[1])
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600,
        "0600 local file must stay 0600"
    );
    assert_eq!(
        fs::metadata(&inbox_delivered[2])
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644,
        "0644 local file must land 0644"
    );

    let shared_delivered = deliver_to_host_with(
        std::slice::from_ref(&private_dir),
        &DeliveryDestination::Directory(shared_dir.path().to_string_lossy().into_owned()),
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(
        fs::metadata(&shared_delivered[0])
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700,
        "0700 local folder must stay 0700 inside a 0755 destination"
    );
    assert_eq!(
        fs::read(Path::new(&shared_delivered[0]).join("token.txt")).unwrap(),
        b"top-secret"
    );
    assert!(!shared_dir.path().join(".sheprd-publish.lock").exists());
}

#[test]
fn concurrent_file_and_folder_drops_never_collide_or_nest() {
    let dest = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let dest_str = dest.path().to_string_lossy().into_owned();
    let home_path = home.path().to_path_buf();

    // 6 concurrent file deliveries of the same basename.
    let mut handles = Vec::new();
    for i in 0..6u8 {
        let dest_str = dest_str.clone();
        let home_path = home_path.clone();
        handles.push(std::thread::spawn(move || {
            let src = tempfile::tempdir().unwrap();
            let file = src.path().join("race.txt");
            fs::write(&file, format!("worker-{i}")).unwrap();
            let cancelled = AtomicBool::new(false);
            deliver_to_host_with(
                std::slice::from_ref(&file),
                &DeliveryDestination::Directory(dest_str),
                &cancelled,
                |_, _| {},
                |script| Ok(local_shell(&home_path, script)),
            )
            .unwrap()
        }));
    }
    let mut file_paths: Vec<String> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    file_paths.sort();
    file_paths.dedup();
    assert_eq!(
        file_paths.len(),
        6,
        "all 6 file drops must have unique paths"
    );
    let mut contents: Vec<String> = file_paths
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    contents.sort();
    assert_eq!(
        contents,
        vec![
            "worker-0", "worker-1", "worker-2", "worker-3", "worker-4", "worker-5"
        ]
    );

    // 6 concurrent folder deliveries of the same basename.
    let mut dir_handles = Vec::new();
    for i in 0..6u8 {
        let dest_str = dest_str.clone();
        let home_path = home_path.clone();
        dir_handles.push(std::thread::spawn(move || {
            let src = tempfile::tempdir().unwrap();
            let folder = src.path().join("tree");
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("id.txt"), format!("dir-{i}")).unwrap();
            fs::write(folder.join(".hidden"), b"dot").unwrap();
            let cancelled = AtomicBool::new(false);
            deliver_to_host_with(
                std::slice::from_ref(&folder),
                &DeliveryDestination::Directory(dest_str),
                &cancelled,
                |_, _| {},
                |script| Ok(local_shell(&home_path, script)),
            )
            .unwrap()
        }));
    }
    let mut dir_paths: Vec<String> = dir_handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    dir_paths.sort();
    dir_paths.dedup();
    assert_eq!(
        dir_paths.len(),
        6,
        "all 6 folder drops must have unique paths"
    );
    let mut dir_contents: Vec<String> = dir_paths
        .iter()
        .map(|p| {
            // Must never have nested a second `tree/` inside another drop.
            assert!(!Path::new(p).join("tree").exists(), "nested inside {p}");
            assert_eq!(fs::read(Path::new(p).join(".hidden")).unwrap(), b"dot");
            fs::read_to_string(Path::new(p).join("id.txt")).unwrap()
        })
        .collect();
    dir_contents.sort();
    assert_eq!(
        dir_contents,
        vec!["dir-0", "dir-1", "dir-2", "dir-3", "dir-4", "dir-5"]
    );
}

#[test]
fn delivers_top_level_symlinked_folder_while_preserving_internal_symlinks() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let real_dir = src.path().join("real-data");
    fs::create_dir(&real_dir).unwrap();
    fs::write(real_dir.join("file.txt"), b"ok").unwrap();
    fs::write(real_dir.join(".env"), b"SECRET=1").unwrap();
    std::os::unix::fs::symlink("file.txt", real_dir.join("alias.txt")).unwrap();
    let link_dir = src.path().join("linked-folder");
    std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();

    let cancelled = AtomicBool::new(false);
    let delivered = deliver_to_host_with(
        std::slice::from_ref(&link_dir),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();

    assert!(delivered[0].ends_with("/sheprd-inbox/linked-folder"));
    let landed = Path::new(&delivered[0]);
    assert!(landed.is_dir());
    assert_eq!(fs::read(landed.join("file.txt")).unwrap(), b"ok");
    assert_eq!(fs::read(landed.join(".env")).unwrap(), b"SECRET=1");
    let alias_meta = fs::symlink_metadata(landed.join("alias.txt")).unwrap();
    assert!(alias_meta.file_type().is_symlink());
}

#[test]
fn stalled_folder_stream_cancels_promptly() {
    let (mut writer, _reader) = UnixStream::pair().unwrap();
    writer.set_nonblocking(true).unwrap();
    let cancelled = std::sync::Arc::new(AtomicBool::new(false));
    let trigger = cancelled.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        trigger.store(true, std::sync::atomic::Ordering::Release);
    });
    // Spawn `sleep` directly rather than `/bin/sh -c "sleep 30"` so ChildGuard
    // kills the sleeping process itself instead of leaving a 30s orphan that
    // could hold an inherited UnixStream fd open on macOS during parallel tests.
    let mut stalled = Command::new("sleep");
    stalled.arg("30");
    let started = Instant::now();
    let mut last = Instant::now();
    let result = stream_tar_command(stalled, &mut writer, &cancelled, &mut last, |_| {});
    assert!(matches!(result, Err(Error::UploadCancelled)));
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "stalled folder stream took {:?} to cancel",
        started.elapsed()
    );
}

#[test]
fn partial_batch_failure_returns_already_delivered_prefix() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let first = src.path().join("first.txt");
    let second = src.path().join("second.txt");
    fs::write(&first, b"one").unwrap();
    fs::write(&second, b"two").unwrap();

    let cancelled = AtomicBool::new(false);
    let mut calls = 0usize;
    let err = deliver_to_host_with(
        &[first, second],
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| {
            calls += 1;
            if calls == 1 {
                Ok(local_shell(home.path(), script))
            } else {
                Err(Error::UploadTimeout)
            }
        },
    )
    .unwrap_err();

    assert!(matches!(err.source, Error::UploadTimeout));
    assert_eq!(err.delivered.len(), 1);
    assert!(err.delivered[0].ends_with("/sheprd-inbox/first.txt"));
}

#[test]
fn stream_tar_handles_peer_close_on_trailing_padding_and_keeps_tar_exit_status() {
    struct BrokenPipeWriter;
    impl Write for BrokenPipeWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let cancelled = AtomicBool::new(false);
    let mut last = Instant::now();
    let mut ok_cmd = Command::new("/bin/sh");
    ok_cmd.args(["-c", "printf 'trailing-padding'"]);
    stream_tar_command(ok_cmd, &mut BrokenPipeWriter, &cancelled, &mut last, |_| {}).unwrap();

    let mut fail_cmd = Command::new("/bin/sh");
    fail_cmd.args(["-c", "printf 'partial'; exit 7"]);
    let err = stream_tar_command(
        fail_cmd,
        &mut BrokenPipeWriter,
        &cancelled,
        &mut last,
        |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, Error::UploadExit { .. }), "got {err:?}");
}
