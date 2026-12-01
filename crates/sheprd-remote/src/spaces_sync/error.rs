//! Errors produced while inspecting hosts, planning a space sync, or cloning
//! missing repositories and creating linked worktrees onto a destination host.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("Sync cancelled.")]
    Cancelled,
    #[error("{0}")]
    Client(#[from] sheprd_client::Error),
    #[error("Could not find that project on the source host.")]
    ProjectNotFound,
    #[error(transparent)]
    Teleport(#[from] crate::teleport::Error),
    #[error("At least two connected hosts are needed to sync spaces.")]
    TooFewHosts,
    #[error("Git did not report the new worktree's folder.")]
    WorktreePathMissing,
    // keep-sorted end
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
