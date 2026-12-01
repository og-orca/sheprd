# Syncing spaces (folders) and linked Git worktrees across connected hosts.

sync-spaces-title = Sync spaces across hosts
# $project is a repository name; $host is the destination host's name.
sync-spaces-project-title = Sync { $project } → { $host }
sync-spaces-choose-title = Sync { $project } to another host
sync-spaces-choose-note = Choose which connected host should receive { $project } and its open linked worktrees from { $source }.
sync-spaces-need-hosts = Connect at least two hosts to sync spaces.
sync-spaces-need-other-host = Connect another host to sync this project.
sync-spaces-scanning = Checking spaces across { $count ->
        [one] { $count } host…
       *[other] { $count } hosts…
    }
sync-spaces-scanning-project = Checking { $project } on { $source } and { $destination }…
sync-spaces-scanning-note = Comparing open folders and Git repositories across connected hosts.
sync-spaces-scanning-note-worktrees = Comparing open folders, Git repositories, and linked worktrees across connected hosts.

sync-spaces-include-worktrees = Include linked worktrees

sync-spaces-in-sync = All { $hosts } connected hosts already have the same spaces.
sync-spaces-project-in-sync = { $destination } already has { $project } and all of its open worktrees.
sync-spaces-summary-parts = { $summary } across { $hosts } connected hosts.
sync-spaces-project-summary-parts = { $summary } on { $destination }.
sync-spaces-part-open = open { $count ->
        [one] { $count } existing folder
       *[other] { $count } existing folders
    }
sync-spaces-part-clone = clone { $count ->
        [one] { $count } missing repository
       *[other] { $count } missing repositories
    }
sync-spaces-part-worktree = create { $count ->
        [one] { $count } linked worktree
       *[other] { $count } linked worktrees
    }
sync-spaces-action-open = Open
sync-spaces-action-clone = Clone
sync-spaces-action-worktree = Worktree
sync-spaces-more = and { $count } more
sync-spaces-skipped-summary = { $count ->
        [one] { $count } folder will be skipped (missing non-Git folder or path already in use).
       *[other] { $count } folders will be skipped (missing non-Git folders or paths already in use).
    }
sync-spaces-dirty-worktrees = { $count ->
        [one] { $count } linked worktree has uncommitted changes on its source host; only its committed branch is synced.
       *[other] { $count } linked worktrees have uncommitted changes on their source hosts; only their committed branches are synced.
    }
sync-spaces-host-error = Could not check { $host }: { $error }
sync-spaces-note = Existing spaces on every host are kept; linked worktrees are skipped.
sync-spaces-note-worktrees = Existing spaces and worktrees on every host are kept untouched.

sync-spaces-cancel = Cancel
sync-spaces-close = Close
sync-spaces-submit = Sync
sync-spaces-hide = Hide
sync-spaces-stop = Stop

sync-spaces-running-title = Syncing spaces ({ $done } of { $total })
sync-spaces-running-cloning = Cloning { $space } on { $host }…
sync-spaces-running-worktree = Creating worktree { $space } on { $host }…
sync-spaces-running-opening = Opening { $space } on { $host }…
sync-spaces-running-note = Hiding this dialog leaves the sync running in the background.

sync-spaces-failed-title = Could not sync spaces
sync-spaces-error-cancelled = Sync cancelled.
sync-spaces-error-project-not-found = Could not find that project on its source host.
sync-spaces-error-worktree-path = Git did not report the new worktree's folder.

sync-spaces-done = { $opened ->
        [0] Spaces are already in sync across hosts.
        [one] Synced { $opened } space across hosts.
       *[other] Synced { $opened } spaces across hosts.
    }
sync-spaces-partial = { $opened ->
        [one] Synced { $opened } space; { $failed } failed.
       *[other] Synced { $opened } spaces; { $failed } failed.
    }
sync-spaces-cancelled = { $opened ->
        [0] Space sync cancelled.
        [one] Space sync cancelled after opening { $opened } space.
       *[other] Space sync cancelled after opening { $opened } spaces.
    }
