//! The table of events. A line that is not in here cannot be written. docs/design/log.md, section 11, says what to do about each, and a test
//! holds the two together.

use std::net::IpAddr;

use super::{Cause, Host, Level, Own, Row, Who};
#[cfg(not(target_arch = "wasm32"))]
use super::{LOG, Log};

// These count attempts, even if the level or an earlier event keeps the line out of the log.
#[cfg(not(target_arch = "wasm32"))]
macro_rules! count {
    (auth, signed_in, $event:ident) => {
        crate::metrics::sign_in($event.with, "signed_in")
    };
    (auth, not_signed_in, $event:ident) => {
        crate::metrics::sign_in($event.with, "not_signed_in")
    };
    (auth, provider_failed, $event:ident) => {
        crate::metrics::sign_in("provider", "provider_failed")
    };
    (auth, bad_key, $event:ident) => {
        crate::metrics::wrong_key($event.kind)
    };
    ($part:ident, $name:ident, $event:ident) => {};
}

macro_rules! events {
    ($($part:ident {$(
        #[doc = $says:literal]
        $name:ident: $level:ident $(each $each:literal)? $(all $all:literal)? $(per $($by:ident)+)? { $($field:ident: $kind:ty),* }
    )*})*) => {
        /// The first word of an event. Each can have a level of its own.
        pub const PARTS: &[&str] = &[$(stringify!($part)),*];

        #[allow(non_camel_case_types)]
        enum Part { $($part),* }

        /// One for each row, as `event::<part>::<name> { … }.log()`.
        #[allow(non_camel_case_types)]
        pub mod event {$(
            pub mod $part {
                use super::super::*;
                $(
                    #[doc = $says]
                    pub struct $name { $(pub $field: $kind),* }

                    #[cfg(target_arch = "wasm32")]
                    impl From<$name> for super::super::super::Record {
                        fn from(event: $name) -> Self {
                            let (row, fields) = event.parts();
                            Self { row, fields }
                        }
                    }

                    impl $name {
                        pub(in crate::log) const ROW: Row = Row {
                            part: Part::$part as usize,
                            event: concat!(stringify!($part), ".", stringify!($name)),
                            says: $says.trim_ascii(),
                            level: Level::$level,
                            per: {
                                #[allow(unused_mut, unused_assignments)]
                                let mut per: Option<&[&str]> = None;
                                $(per = Some(&[$(stringify!($by)),+]);)?
                                per
                            },
                            each: false $(|| $each)?,
                            #[cfg(not(target_arch = "wasm32"))]
                            all: false $(|| $all)?,
                        };

                        /// Writes it in the log of this program.
                        #[cfg(not(target_arch = "wasm32"))]
                        pub fn log(self) {
                            count!($part, $name, self);
                            if let Some(log) = LOG.get() {
                                self.to(log);
                            }
                        }

                        #[cfg(not(target_arch = "wasm32"))]
                        pub(in crate::log) fn to(self, log: &Log) {
                            if log.wants(&Self::ROW) {
                                let (row, fields) = self.parts();
                                log.write(row, fields);
                            }
                        }

                        pub(in crate::log) fn parts(self) -> (&'static Row, Vec<super::super::super::Field>) {
                            (&Self::ROW, vec![$((stringify!($field), self.$field.into())),*])
                        }
                    }
                )*
            }
        )*}

        #[cfg(all(test, not(target_arch = "wasm32")))]
        pub(super) const EVENTS: &[(&str, Level, &str)] =
            &[$($((concat!(stringify!($part), ".", stringify!($name)), Level::$level, $says)),*),*];
    };
}

events! {
    server {
        /// moot starts.
        starting: Info { version: &'static str, process: i64, place: Own }
        /// moot is ready.
        ready: Info { version: &'static str, address: Own, workspaces: i64, ms: f64 }
        /// moot could not start.
        not_started: Error { reason: &'static str, folder: Option<Own> }
        /// moot stops.
        stopping: Info { reason: &'static str }
        /// moot has stopped.
        stopped: Info { ms: f64, up_seconds: i64 }
        /// Stopping took too long, and something was cut off. Nothing that was saved is lost.
        cut_off: Warn { what: &'static str, connections: Option<i64>, streams: Option<i64> }
        /// The last run did not end well: a crash, a kill, or the power.
        unclean_stop: Warn { started: Own }
        /// A setting may be wrong.
        setting: Warn { what: Own }
        /// Nobody has set up this moot yet. moot setup-link makes the link.
        waits_for_setup: Info {}
        /// A database was brought to this version. As it was before, it is in the copy.
        upgraded: Info { workspace: Option<i64>, from: i64, to: i64, ms: f64, copy: Own }
        /// Data from before 0.4.0 was put aside. This moot starts new and does not use it.
        old_data: Warn { folder: Own }
        /// The start put something right.
        repaired: Info { what: &'static str, workspace: Option<i64>, account: Option<i64> }
        /// A folder in the data is of no workspace of this server. It stays as it is.
        strange_folder: Warn { folder: Own }
        /// People in a workspace have no account on this server, so they cannot sign in.
        no_account: Warn { workspace: i64, people: i64, users: Own }
        /// A deleted workspace goes for good then, unless a server admin restores it.
        workspace_goes: Info { workspace: i64, goes: Own }
        /// A deleted workspace is gone for good, and its address is free.
        workspace_gone: Info { workspace: i64 }
        /// A workspace that was not finished could not be removed. The next start tries it again.
        not_removed: Warn { workspace: i64, cause: Cause }
        /// The hourly clean-up is done.
        cleaned: Debug { sessions: i64, events: i64, files: i64, bytes: i64, ms: f64 }
        /// The clean-up could not do all of it. It tries again in an hour.
        not_cleaned: Warn per what { what: &'static str, workspace: Option<i64>, cause: Cause }
        /// Something that runs all the time ended, and was started again.
        restarted: Error per what { what: &'static str, workspace: Option<i64> }
        /// The full health check could not verify a database write.
        health_failed: Warn { step: &'static str }
        /// The server check could not verify its report.
        check_failed: Warn { step: &'static str, request: moot_api::Number }
        /// The disk is nearly full.
        disk_low: Warn per what { what: &'static str, free: i64 }
        /// The disk is full. Nothing new can be written.
        disk_full: Error per what { what: &'static str, free: i64 }
        /// The last hour, in numbers.
        hour: Info {
            requests: i64, failed: i64, slowest_ms: f64, slowest_op: &'static str, longest_wait_ms: f64, pushes: i64,
            pushes_failed: i64, webhooks: i64, webhooks_failed: i64, webhooks_waiting: i64, refused: i64, open: i64, free: i64,
            memory: Option<i64>
        }
        /// moot may open few files at once, so few people fit in.
        few_files: Warn { most: i64 }
        /// The level of the log was changed for a while.
        log_changed: Info all true { account: i64, minutes: i64, action: Option<&'static str> }
        /// A library of moot says that something is wrong.
        library: Warn per library line { library: &'static str, line: Option<i64> }
        /// The log could not be written for a while. What was kept of it follows.
        log_away: Warn { since: Own }
        /// A part of moot broke. This is a bug.
        panic: Error per at { at: Own, said: Option<&'static str> }
        /// These lines did not fit, and are not in the log.
        lines_lost: Warn { lines: i64 }
    }
    http {
        /// Answered.
        request: Debug { code: &'static str, ms: f64, db_ms: Option<f64>, waited_ms: Option<f64>, seq: Option<i64> }
        /// Refused.
        refused: Debug { code: &'static str, field: Option<&'static str> }
        /// Answered, but slowly.
        slow: Warn per workspace op { ms: f64, db_ms: Option<f64>, waited_ms: Option<f64>, held_by: Option<&'static str> }
        /// One token writes very many messages. Perhaps two programs answer each other.
        busy: Warn per workspace token { workspace: i64, token: i64, messages: i64, minutes: i64 }
        /// Failed. This is a bug.
        failed: Error each true per workspace op cause {
            ms: Option<f64>, db_ms: Option<f64>, waited_ms: Option<f64>, held_by: Option<&'static str>, cause: Cause
        }
        /// Could not be done now.
        unavailable: Warn per workspace op cause {
            ms: Option<f64>, db_ms: Option<f64>, waited_ms: Option<f64>, held_by: Option<&'static str>, cause: Cause
        }
        /// Too many tries.
        limited: Warn per limit workspace who { limit: &'static str, who: Who, behind_proxy: Option<&'static str> }
        /// Nobody new gets in.
        not_accepted: Error per cause { cause: Cause, open: i64, most: i64 }
    }
    auth {
        /// Signed in.
        signed_in: Info { account: i64, with: &'static str }
        /// Did not get in.
        not_signed_in: Info per with reason { with: &'static str, reason: &'static str }
        /// A key that does not work.
        bad_key: Info per kind { kind: &'static str }
        /// Many wrong keys come from one address. Often a script with an old one.
        guessing: Warn per ip { ip: IpAddr, tries: i64 }
        /// The login provider did not let moot finish a sign-in.
        provider_failed: Warn per step reason { step: &'static str, reason: &'static str, status: Option<i64>, cause: Option<Cause> }
        /// The login provider works again.
        provider_works_again: Info { failed: i64 }
        /// Refused as from another site. Often a proxy that changes Host.
        wrong_site: Warn per event { host: Host, origin: Option<Host> }
        /// Opened at an address where passkeys do not work.
        wrong_address: Warn per event { host: Host }
    }
    db {
        /// Slow, outside of a request.
        slow: Warn per workspace what { what: &'static str, workspace: Option<i64>, ms: f64, waited_ms: f64, held_by: Option<&'static str> }
        /// A workspace and the server do not agree. The next start puts it right.
        not_copied: Warn { what: &'static str, workspace: i64, account: Option<i64>, user: Option<i64>, cause: Cause }
        /// It could not be noted that a key was used. The key still works.
        not_noted: Warn per what { what: &'static str, workspace: Option<i64>, cause: Cause }
    }
    files {
        /// A file could not be read.
        not_read: Error per workspace cause { workspace: i64, file: Option<i64>, cause: Cause }
        /// A file has a name that moot never gives, so it stays where it is.
        strange_name: Error per workspace { workspace: i64 }
    }
    stream {
        /// Closed.
        closed: Debug { reason: &'static str, seconds: i64, sent: i64 }
        /// Closed by moot, and not by who reads it.
        cut: Warn per reason workspace user { reason: &'static str, workspace: i64, user: i64, cause: Option<Cause> }
        /// The open pages were not told who is there.
        not_told: Warn per workspace { workspace: i64, cause: Cause }
    }
    push {
        /// Sent.
        sent: Debug { service: &'static str, ms: f64 }
        /// Not sent.
        skipped: Debug { reason: &'static str }
        /// A push did not go out.
        failed: Warn per workspace service reason {
            workspace: i64, service: Option<&'static str>, reason: &'static str, status: Option<i64>, cause: Option<Cause>
        }
        /// No push gets through to this service.
        service_down: Warn per service { service: &'static str, reason: &'static str, browsers: i64 }
        /// Pushes go out again.
        works_again: Info { service: &'static str, failed: i64 }
        /// Pushes were dropped, because too many wait.
        dropped: Warn per workspace { workspace: i64, pushes: i64 }
        /// A browser gets no more pushes.
        ended: Info { workspace: i64, user: i64, reason: &'static str }
    }
    hook {
        /// Sent.
        sent: Debug { workspace: i64, webhook: i64, seq: i64, ms: f64 }
        /// A webhook did not arrive. moot goes on trying.
        failed: Warn per workspace webhook {
            workspace: i64, webhook: i64, seq: Option<i64>, reason: &'static str, status: Option<i64>, cause: Option<Cause>,
            tries: i64, again_seconds: i64
        }
        /// A webhook works again.
        works_again: Info { workspace: i64, webhook: i64, tries: i64, waiting: Option<i64> }
        /// Very much goes through a webhook. Perhaps it hears itself.
        busy: Warn per workspace webhook { workspace: i64, webhook: i64, way: &'static str, deliveries: i64, minutes: i64 }
        /// Events are lost for a webhook. They were left out after 3 days, or are not stored any more.
        lost: Error { workspace: i64, webhook: i64, events: Option<i64> }
        /// A webhook sends nothing.
        stopped: Warn { workspace: i64, webhook: Option<i64>, reason: &'static str, cause: Option<Cause> }
        /// What another tool posted was refused.
        refused: Info per workspace webhook { workspace: i64, webhook: i64, code: &'static str }
    }
    app {
        /// The web app broke in a browser.
        failed: Warn per kind at {
            kind: &'static str, page: &'static str, error: &'static str, at: Option<Own>, version: &'static str,
            answer_request: Option<moot_api::Number>
        }
    }
    action {
        /// Done.
        done: Info all true { op: &'static str, by: Option<i64>, token: Option<i64>, on: &'static str, id: Option<i64> }
    }
}
