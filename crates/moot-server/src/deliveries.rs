//! Delivery counts since this server started. The log, server.check and metrics share the same decisions about failures.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use moot_api::{PushCheck, PushSkipped, Time, WebhookCheck};

use crate::{Server, auth, hooks, push, store};

#[derive(Default)]
pub(crate) struct Deliveries(Mutex<Totals>);

#[derive(Default)]
struct Totals {
    pushes: BTreeMap<&'static str, Pushes>,
    webhooks: BTreeMap<(i64, i64), Tries>,
    // These outlive the individual webhooks. Only incoming and outgoing, never a webhook id.
    by_way: BTreeMap<&'static str, Tries>,
}

#[derive(Default)]
struct Pushes {
    tries: Tries,
    last_sent_at: Option<Time>,
    skipped: BTreeMap<&'static str, u64>,
}

#[derive(Default, Clone, Copy)]
struct Tries {
    sent: u64,
    failed: u64,
}

impl Tries {
    fn add(&mut self, sent: bool) {
        let count = if sent { &mut self.sent } else { &mut self.failed };
        *count = count.saturating_add(1);
    }

    fn totals(self, label: &'static str) -> [(&'static str, &'static str, u64); 2] {
        [(label, "sent", self.sent), (label, "failed", self.failed)]
    }
}

impl Deliveries {
    fn totals(&self) -> MutexGuard<'_, Totals> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, service: Option<&'static str>, sent: bool, now: Time) {
        let mut totals = self.totals();
        let pushes = totals.pushes.entry(service.unwrap_or("none")).or_default();
        pushes.tries.add(sent);
        if sent {
            pushes.last_sent_at = Some(now);
        }
    }

    pub fn skipped(&self, service: Option<&'static str>, reason: &'static str) {
        let mut totals = self.totals();
        // A notification without a subscription has no service.
        let pushes = totals.pushes.entry(service.unwrap_or("none")).or_default();
        let count = pushes.skipped.entry(reason).or_default();
        *count = count.saturating_add(1);
    }

    pub fn webhook(&self, workspace: i64, id: i64, way: &'static str, sent: bool) {
        let mut totals = self.totals();
        totals.webhooks.entry((workspace, id)).or_default().add(sent);
        totals.by_way.entry(way).or_default().add(sent);
    }

    pub fn deleted(&self, workspace: i64, id: i64) {
        self.totals().webhooks.remove(&(workspace, id));
    }

    #[allow(dead_code)] // Read by the metrics page from M5.3-07.
    pub fn push_totals(&self) -> Vec<(&'static str, &'static str, u64)> {
        let mut all = Vec::new();
        for (&service, pushes) in &self.totals().pushes {
            all.extend(pushes.tries.totals(service));
            all.extend(pushes.skipped.iter().map(|(&reason, &count)| (service, reason, count)));
        }
        all
    }

    #[allow(dead_code)] // Read by the metrics page from M5.3-07.
    pub fn webhook_totals(&self) -> Vec<(&'static str, &'static str, u64)> {
        self.totals().by_way.iter().flat_map(|(&way, tries)| tries.totals(way)).collect()
    }
}

#[derive(Default, Clone)]
pub(crate) struct Snapshot {
    pub pushes: Vec<PushCheck>,
    pub webhooks: Vec<WebhookCheck>,
    pub push_fails: bool,
    pub webhook_fails: bool,
    pub webhook_busy: bool,
    pub oldest_waiting_seconds: u64,
}

pub(crate) async fn snapshot(server: &Server) -> store::Result<Snapshot> {
    let mut snapshot = Snapshot::default();
    let now = server.clock.now();
    // Also forget closed workspaces and late arrivals after deletion. Keep new hooks that start during these reads.
    let mut gone: BTreeSet<_> = server.deliveries.totals().webhooks.keys().copied().collect();
    // A browser can subscribe in several workspaces. Only its hash is needed, and only during this count.
    let mut browsers = BTreeMap::<_, HashSet<_>>::new();
    for app in server.workspaces() {
        let any = app.any_push_service;
        let (seen, queues) = app
            .store
            .read(move |tx| {
                store::Subscription::active(tx, |endpoint| {
                    if let Some(service) = push::service(endpoint, any) {
                        browsers.entry(service).or_default().insert(auth::hash(endpoint));
                    }
                    true
                })?;
                Ok((browsers, store::webhook_queues(tx)?))
            })
            .await?;
        browsers = seen;
        for queue in queues {
            let key = (app.id, queue.id);
            gone.remove(&key);
            snapshot.webhook_fails |= queue.failing;
            snapshot.webhook_busy |= hooks::busy(&app, queue.id, now);
            if let Some(oldest) = queue.oldest {
                let age = now.0.saturating_sub(oldest.0).max(0) as u64 / 1000;
                snapshot.oldest_waiting_seconds = snapshot.oldest_waiting_seconds.max(age);
            }
            let Tries { sent, failed } = server.deliveries.totals().webhooks.get(&key).copied().unwrap_or_default();
            snapshot.webhooks.push(WebhookCheck {
                workspace_id: app.id,
                id: queue.id,
                sent,
                failed,
                waiting: queue.waiting,
            });
        }
    }
    snapshot.webhooks.sort_by_key(|one| (one.workspace_id, one.id));
    snapshot.push_fails = browsers.keys().any(|service| server.post.down(service));
    let mut totals = server.deliveries.totals();
    for key in gone {
        totals.webhooks.remove(&key);
    }
    let services: BTreeSet<_> = browsers.keys().chain(totals.pushes.keys()).copied().collect();
    let empty = Pushes::default();
    for service in services {
        let pushes = totals.pushes.get(service).unwrap_or(&empty);
        let skipped =
            pushes.skipped.iter().map(|(&reason, &count)| PushSkipped { reason: reason.into(), count }).collect();
        snapshot.pushes.push(PushCheck {
            service: service.into(),
            sent: pushes.tries.sent,
            failed: pushes.tries.failed,
            skipped,
            last_sent_at: pushes.last_sent_at,
            browsers: browsers.get(service).map_or(0, |seen| seen.len() as u64),
        });
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use moot_api::EventBody;

    use super::*;
    use crate::{Clock, Settings, demo};

    #[test]
    fn metrics_keep_the_totals_but_not_deleted_webhooks() {
        let counts = Deliveries::default();
        counts.push(Some("test"), true, Time(1));
        counts.push(Some("test"), false, Time(2));
        counts.skipped(Some("test"), "looking");
        assert_eq!(counts.push_totals(), [("test", "sent", 1), ("test", "failed", 1), ("test", "looking", 1)]);
        counts.webhook(1, 1, "incoming", true);
        for id in 1..=1000 {
            counts.webhook(2, id, "outgoing", false);
            counts.deleted(2, id);
        }
        assert_eq!(counts.totals().webhooks.len(), 1);
        assert_eq!(
            counts.webhook_totals(),
            [("incoming", "sent", 1), ("incoming", "failed", 0), ("outgoing", "sent", 0), ("outgoing", "failed", 1000)]
        );
    }

    #[tokio::test]
    async fn only_events_for_the_receiver_wait_and_a_browser_counts_once() {
        let clock = Clock::stopped_at(Time(1_800_000_000_000));
        let server = demo::server(Settings { clock: clock.clone(), ..Default::default() }).await.unwrap();
        let shop = server.at("harbour-bikes");
        for app in server.workspaces() {
            let now = clock.now();
            app.store
                .write(move |tx, _| {
                    let browser = store::Subscription {
                        user_id: 1,
                        session_id: 1,
                        endpoint: "https://web.push.apple.com/private".into(),
                        p256dh: String::new(),
                        auth: String::new(),
                    };
                    store::add_subscription(tx, &browser, now)
                })
                .await
                .unwrap();
        }
        for user_id in [Some(1), None] {
            shop.store
                .write(move |tx, out| {
                    let body = EventBody::WorkspaceUpdated { workspace: store::workspace(tx)? };
                    out.events.push(store::Sent { channel_id: None, user_id, body });
                    Ok(())
                })
                .await
                .unwrap();
            clock.advance(Duration::from_secs(30));
        }
        let check = snapshot(&server).await.unwrap();
        assert_eq!(check.pushes[0].service, "push.apple.com");
        assert_eq!(check.pushes[0].browsers, 1);
        assert_eq!((check.webhooks[0].waiting, check.webhooks[1].waiting), (0, 1));
        assert_eq!(check.oldest_waiting_seconds, 30);
        let hook = check.webhooks[1].id;
        let now = clock.now();
        shop.store.write(move |tx, _| store::delivered(tx, hook, now, Some(store::newest_seq(tx)?))).await.unwrap();
        assert_eq!(snapshot(&server).await.unwrap().oldest_waiting_seconds, 0);
    }
}
