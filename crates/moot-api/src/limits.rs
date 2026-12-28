use std::time::Duration;

use serde_json::{Value, json};

use crate::{Kind, Op, Right};

/// How often somebody may ask: contract.md, section 6. Each is a bucket that is full at first, and that every call takes one from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// What asks for a passkey, for the secret of a link, or for the way to the login provider.
    Links,
    /// What one person writes, from all their browsers and tokens.
    Messages,
    /// What one person searches, in the same way: a search takes longer than any other question.
    Searches,
    /// What one person uploads, in the same way.
    Uploads,
    /// What one incoming webhook posts.
    Hook,
    /// The workspaces that one account makes: each is a folder, also for 14 days after it was deleted.
    Workspaces,
    /// Every other operation.
    Others,
    /// What one session or token destroys, on top of the bucket that the call counted in already.
    Destroys,
    /// What one person makes for everybody, from all their browsers and tokens. On top of the other too.
    Makes,
}

impl Limit {
    pub const ALL: [Self; 9] = [
        Self::Links,
        Self::Messages,
        Self::Searches,
        Self::Uploads,
        Self::Hook,
        Self::Workspaces,
        Self::Others,
        Self::Destroys,
        Self::Makes,
    ];

    /// For whom one bucket is, how many it holds, and after how many milliseconds it gets one back.
    #[rustfmt::skip]
    const fn about(self) -> (&'static str, u32, u32) {
        match self {
            Self::Links => ("address", 120, 1000),
            Self::Messages => ("user of a workspace", 30, 1000),
            Self::Searches => ("user of a workspace", 20, 500),
            Self::Uploads => ("user of a workspace", 60, 1000),
            Self::Hook => ("webhook", 30, 1000),
            Self::Workspaces => ("account", 10, 60_000),
            Self::Others => ("session or token, or the address when there is none", 300, 50),
            Self::Destroys => ("session or token", 30, 10_000),
            Self::Makes => ("user of a workspace", 30, 60_000),
        }
    }

    /// What the log calls it. Those that hold something else have their word there.
    pub fn word(self) -> &'static str {
        match self {
            Self::Links => "links",
            Self::Messages => "messages",
            Self::Searches => "searches",
            Self::Uploads => "uploads",
            Self::Hook => "webhook",
            Self::Workspaces => "workspaces",
            Self::Others => "others",
            Self::Destroys => "destroys",
            Self::Makes => "makes",
        }
    }

    /// For whom one bucket is, in words.
    pub fn per(self) -> &'static str {
        self.about().0
    }

    /// How many calls can come at once.
    pub fn size(self) -> u32 {
        self.about().1
    }

    /// After this long there is room for one more.
    pub fn every(self) -> Duration {
        Duration::from_millis(self.about().2.into())
    }

    /// For the document.
    pub(crate) fn shown(self) -> Value {
        let (per, size, every_ms) = self.about();
        json!({"per": per, "size": size, "every_ms": every_ms})
    }
}

/// The bucket of an operation or a step.
pub(crate) fn limit_of(id: &str) -> Limit {
    match id {
        "setup.start"
        | "setup.finish"
        | "auth.start"
        | "auth.finish"
        | "auth.use_link"
        | "auth.use_provider"
        | "passkey.start"
        | "passkey.finish"
        | "provider.start"
        | "provider.again"
        | "allow.show"
        | "allow.answer"
        | "invite.show"
        | "invite.start"
        | "invite.finish"
        | "invite.use_provider"
        | "invite.join" => Limit::Links,
        "workspace.create" => Limit::Workspaces,
        "message.send" => Limit::Messages,
        "message.search" => Limit::Searches,
        _ => Limit::Others,
    }
}

impl Op {
    pub fn limit(&self) -> Limit {
        limit_of(self.id)
    }

    /// A second bucket, for the calls that destroy or make something, or that have a file in them. A call that does not costs nothing there.
    pub fn limit_on_top(&self) -> Option<Limit> {
        match self.id {
            "channel.create" | "user.create_bot" | "dm.open" | "message.send" => Some(Limit::Makes),
            "file.upload" => Some(Limit::Uploads),
            // An overwrite keeps nothing of what was there.
            _ if self.kind == Kind::Overwrite || self.asks_for_sure() => Some(Limit::Destroys),
            _ => None,
        }
    }

    /// Whether it has a field `sure`. What a person says yes to in the browser asks there.
    pub fn asks_for_sure(&self) -> bool {
        self.kind == Kind::Destructive && self.right != Right::Passkey
    }
}
