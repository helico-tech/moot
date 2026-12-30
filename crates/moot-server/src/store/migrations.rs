//! Both SQLite hosts run the common files in one local transaction. Append new files at the end
//! of their list, including after any host-specific entries: the stamp counts files on that host.

/// Which of the two kinds of database: contract.md, section 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `server.db`: accounts, sessions, links, and which workspaces there are.
    Server,
    /// `moot.db`: everything of one workspace.
    Workspace,
}

impl Kind {
    pub(super) fn migrations(self) -> &'static [&'static str] {
        match self {
            Self::Server => &[
                include_str!("../../migrations/server/0001_start.sql"),
                include_str!("../../migrations/server/0002_tokens.sql"),
                include_str!("../../migrations/server/0003_deleted.sql"),
                include_str!("../../migrations/server/0004_actions.sql"),
                include_str!("../../migrations/server/0005_uploads.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0001_directory.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0003_limits.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0004_bucket_clock.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0005_special_limits.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0002_access.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0013_access_expiry.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0006_public_limits.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0007_address_clock.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0009_diagnostics.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0010_temporary_log.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0012_log_run.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0014_timings.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0016_rate_clock.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0008_push.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0011_webhook_limits.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0015_push_expiry.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/server/0017_guessing.sql"),
            ],
            Self::Workspace => &[
                include_str!("../../migrations/workspace/0001_start.sql"),
                include_str!("../../migrations/workspace/0002_files.sql"),
                include_str!("../../migrations/workspace/0003_push.sql"),
                include_str!("../../migrations/workspace/0004_webhooks.sql"),
                include_str!("../../migrations/workspace/0005_place.sql"),
                include_str!("../../migrations/workspace/0006_deliveries.sql"),
                include_str!("../../migrations/workspace/0007_rights.sql"),
                include_str!("../../migrations/workspace/0008_pushes_off.sql"),
                include_str!("../../migrations/workspace/0009_token_ids.sql"),
                include_str!("../../migrations/workspace/0010_webhook_delivery.sql"),
                include_str!("../../migrations/workspace/0011_actions.sql"),
                include_str!("../../migrations/workspace/0012_uploads.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0001_identity.sql"),
                include_str!("../../migrations/workspace/0013_upload_quota.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0007_membership_epoch.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0008_upload_cleanup.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0002_limits.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0003_bucket_clock.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0005_special_limits.sql"),
                include_str!("../../migrations/workspace/0014_invite_ids.sql"),
                include_str!("../../migrations/workspace/0015_bot_renames.sql"),
                // Integrated 0014 and the independent Worker expiry migration both create invites_ended.
                // Drop it just before 0009 recreates it in this transaction, preserving every earlier stamp.
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0010_invite_index.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0009_membership_expiry.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0011_rate_clock.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0004_webhook_retry.sql"),
                #[cfg(target_arch = "wasm32")]
                include_str!("../../migrations/worker/workspace/0006_push.sql"),
            ],
        }
    }
}
