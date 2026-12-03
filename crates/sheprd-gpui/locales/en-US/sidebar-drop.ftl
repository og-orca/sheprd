# Dragging local files onto the sidebar to deliver them to a remote host or
# one of its worktrees.

# Heading at the top of the Spaces sidebar while local files are dragged over it.
sidebar-drop-heading = Drop onto a host or worktree
# Default destination shown on each remote host drop card.
sidebar-drop-inbox = ~/sheprd-inbox/
# Short action cue on a droppable host card.
sidebar-drop-here = Drop here
# Overflow line when a host has more open worktrees than the drop card lists;
# $count is the number of remaining worktrees.
sidebar-drop-more-worktrees = +{ $count } more
# Subtitle on a paused remote host drop card.
sidebar-drop-paused = Resume host to drop files
# Subtitle on an offline remote host drop card.
sidebar-drop-offline = Offline
# Subtitle on a host whose platform does not support direct delivery.
sidebar-drop-unsupported = Not available on this platform
# Inline percentage shown on a host or worktree row while uploading.
sidebar-drop-percent = { $percent }%
# Inline button shown on a row once the upload finishes.
sidebar-drop-copy-path = Copy path
# Inline button label right after the remote path has been copied.
sidebar-drop-copied = Copied
# Inline status label when an upload fails.
sidebar-drop-failed = Failed
# Inline button to try a failed upload again.
sidebar-drop-retry = Retry
# Tooltip / screen-reader label for the inline cancel button.
sidebar-drop-cancel = Cancel upload
# Tooltip / screen-reader label for dismissing a finished or failed upload row.
sidebar-drop-dismiss = Dismiss
# Brief flash message after copying a delivered remote path; $path is the path.
sidebar-drop-path-copied = Copied { $path }
# Error shown if a user drops onto a row that already has an upload running;
# $host is the destination host label.
sidebar-drop-busy = Wait for the active upload on { $host } to finish.
