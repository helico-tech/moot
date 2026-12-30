//! Browser effects stay in this Server turn. Neither the cookie nor the key crosses into a workspace.
use super::{Command, Request, Result, Revoked, Server, json, unavailable};
use moot_api::{
    Account, AskProvider, DeletePasskey, Done, Finish, FinishPasskey, KeepPasskey, MakeSignInLink, MyWorkspace,
    Nothing, RevokeSession, ServerInfo, SetupDone, Start, StartSetup, Time, UpdatePasskey, UseProvider, UseSignInLink,
};
use moot_server::{
    Clock, VERSION, credentials,
    identity::{Asks, FRESH, SignedIn, With},
    input, oidc,
    passkeys::{self, Person, Site, What, Whose},
    row::Row,
    secrets,
    session::{self, Invited, Opening, Wanted, Way},
    store::{
        self, Transaction, Uid,
        lifecycle::{self, Key},
    },
    text,
};
use serde_json::Value;

/// Fetch ran without the Server lock. A logout, revocation or rotation must win.
pub(super) fn same_session(tx: &Transaction, me: Option<&SignedIn>, now: Time) -> store::Result<bool> {
    let Some(me) = me else { return Ok(true) };
    Ok(store::session_hash(tx, me.session()?.id, now)? == Some(me.hash))
}

impl Request {
    pub(super) fn agent(&self) -> String {
        self.user_agent.as_deref().unwrap_or_default().chars().take(300).collect()
    }

    pub(super) fn opening(&self, asks: &Asks) -> Result<(String, Opening)> {
        Opening::prepare(asks, self.agent(), Clock.now())
    }

    pub(super) fn whose(&self, asks: &Asks) -> Whose {
        asks.account.as_ref().map_or_else(|| Whose::Address(self.address()), |me| Whose::Account(me.id))
    }
}

impl Server {
    pub(super) fn passkey<T>(&self, check: impl FnOnce() -> Result<T>) -> Result<T> {
        #[cfg(not(feature = "worker-checks"))]
        return check();
        #[cfg(feature = "worker-checks")]
        {
            let (result, refusal) = passkeys::observed(check);
            if let Some(reason) = refusal {
                self.refused_passkey(reason);
            }
            result
        }
    }

    pub(super) fn provider(&self) -> Result<&super::provider::Provider> {
        self.access.provider.as_ref().ok_or_else(credentials::no_provider)
    }

    pub(super) fn shows(&self, me: &SignedIn, sites: &[Site]) -> Result<credentials::Shows> {
        let issuer = self.access.provider.as_ref().map(|p| p.protocol.issuer());
        Ok(self.db.read(|tx| credentials::shows(tx, me.id, sites, issuer.as_deref()))?)
    }

    pub(super) fn fresh(&self, me: &SignedIn, sites: &[Site], now: Time) -> Result<()> {
        let session = me.session()?;
        if session.verified_at.0 >= now.0 - FRESH {
            return Ok(());
        }
        let provider = self.access.provider.as_ref();
        credentials::prove(session, self.shows(me, sites)?, provider.map(|p| p.name.as_str()))
    }

    fn begin_provider(&self, asks: &Asks, request: &Request, site: &Site, aim: oidc::Aim) -> Result<Value> {
        let (start, tie) =
            oidc::begin(&self.access.attempts, request.whose(asks), site, aim, asks.account.as_ref(), Clock.now())?;
        let _ = self.tie.set(tie);
        json(start)
    }

    pub(super) async fn login(
        &self,
        asks: &Asks,
        op: Row,
        input: Value,
        request: &Request,
        asked_by: Option<i64>,
    ) -> Result<Value> {
        let now = Clock.now();
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        match op.id {
            "server.info" => {
                input::read::<Nothing>(input)?;
                json(ServerInfo {
                    version: VERSION.into(),
                    needs_setup: !self.db.read(store::has_accounts)?,
                    open_url: None,
                    provider: self.access.provider.as_ref().map(|p| p.name.clone()),
                    demo: None,
                })
            }
            "setup.start" => {
                let StartSetup { token, workspace_name, workspace_address, name, handle } = input::read(input)?;
                let Wanted { workspace_name, address, name, handle } =
                    Wanted::of(&workspace_name, &workspace_address, &name, &handle)?;
                let token = secrets::hash(&token);
                self.db.read(|tx| self.access.keys.check_setup(tx, token))?;
                let uid = secrets::uid()?;
                let (options, made) = passkeys::ask_for_new(&site, &uid, &handle, &name, Vec::new())?;
                let what = What::Setup { workspace_name, address, token, person: Person { uid, handle, name, made } };
                let attempt = self.access.attempts.add(request.whose(asks), &site, what, now)?;
                json(Start { attempt, options })
            }
            "setup.finish" => self.setup(asks, request, &site, input::read(input)?).await,
            "auth.start" => {
                input::read::<Nothing>(input)?;
                let (options, state) = passkeys::ask_for_one(&site)?;
                let attempt = self.access.attempts.add(request.whose(asks), &site, What::SignIn(state), now)?;
                json(Start { attempt, options })
            }
            "auth.finish" => {
                let Finish { attempt, credential } = input::read(input)?;
                passkeys::check_size(&credential)?;
                let account = self.passkey(|| {
                    let What::SignIn(state) = self.access.attempts.take(&attempt, &site, now)? else {
                        return Err(passkeys::too_late());
                    };
                    let shown = self.db.read(session::lookup_passkey(site, credential, None)?)?.verify(state)?;
                    let (secret, opening) = request.opening(asks)?;
                    let account = self.write_credentials(
                        |tx, out| {
                            let me = shown.open(tx, out, &opening, now)?.ok_or_else(passkeys::unknown)?;
                            store::account(tx, me.id)
                        },
                        |_| None,
                    )?;
                    let _ = self.cookie.set(secret);
                    Ok(account)
                })?;
                #[cfg(feature = "worker-checks")]
                self.signed_in(account.id, "passkey");
                json(account)
            }
            "auth.use_provider" => {
                let UseProvider { to } = input::read(input)?;
                self.provider()?;
                let aim = oidc::Aim::SignIn { to: oidc::path(to)? };
                self.begin_provider(asks, request, &site, aim)
            }
            "provider.start" | "provider.again" => {
                let provider = self.provider()?;
                let me = asks.account()?;
                let AskProvider { to, secret } = input::read(input)?;
                let to = oidc::path(to)?;
                let aim = if op.id == "provider.start" {
                    let question = secret
                        .as_deref()
                        .map(|secret| self.going(me, secret, "provider.connect").map(Box::new))
                        .transpose()?;
                    self.db.read(|tx| credentials::not_connected(tx, me.id, &provider.protocol.issuer()))?;
                    let generation = self.access.attempts.connecting(me.id, now)?;
                    oidc::Aim::Connect { generation, session: me.session()?.id, to, question }
                } else {
                    let link = secret.as_deref().map(secrets::hash);
                    oidc::again(self.shows(me, std::slice::from_ref(&site))?, me, to, link)?
                };
                self.begin_provider(asks, request, &site, aim)
            }
            "provider.disconnect" => {
                self.provider()?;
                input::read::<moot_api::OnlyQuestion>(input)?;
                let me = asks.account()?;
                self.write_credentials(
                    |tx, out| credentials::disconnect(tx, out, me, Some(site.host()), now),
                    |changed| changed.then_some(Revoked::Provider(me)),
                )?;
                json(Done {})
            }
            "auth.use_link" => {
                let UseSignInLink { token } = input::read(input)?;
                let (secret, opening) = request.opening(asks)?;
                let account = self.write_credentials(
                    |tx, out| {
                        let id = self.access.keys.use_link(tx, out, secrets::hash(&token), now)?;
                        opening.open(tx, out, id, None)?;
                        store::account(tx, id)
                    },
                    |_| None,
                )?;
                #[cfg(feature = "worker-checks")]
                self.signed_in(account.id, "link");
                let _ = self.cookie.set(secret);
                json(account)
            }
            "auth.list_sessions" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                json(self.db.read(|tx| session::list(tx, me, now))?)
            }
            "account.sign_in_link" => {
                let which: MakeSignInLink = input::read(input)?;
                let actor = asks.actor(op.id, op.noting().ok_or_else(unavailable)?, asked_by)?;
                let make = credentials::make_link(
                    asks.account()?.clone(),
                    which.account,
                    &site,
                    actor,
                    asked_by.is_some(),
                    now,
                )?;
                json(self.db.write(make, |_| {})?)
            }
            "auth.revoke_session" => {
                let which: RevokeSession = input::read(input)?;
                let me = asks.account()?;
                let current = self.write_credentials(
                    |tx, out| session::revoke(tx, out, me, which.session_id, now),
                    |_| Some(Revoked::Session(which.session_id)),
                )?;
                if current {
                    let _ = self.cookie.set(String::new());
                }
                json(Done {})
            }
            "passkey.list" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                json(self.db.read(|tx| credentials::list(tx, me, Some(site.host())))?)
            }
            "passkey.start" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                let (account, have) = self.db.read(|tx| {
                    credentials::room(tx, me)?;
                    Ok((store::account(tx, me.id)?, store::credential_ids(tx, me.id, site.host())?))
                })?;
                let (options, made) = passkeys::ask_for_new(&site, &me.uid, &account.handle, &account.name, have)?;
                let what = What::Another { session: me.session()?.id, made };
                let attempt = self.access.attempts.add(request.whose(asks), &site, what, now)?;
                json(Start { attempt, options })
            }
            "passkey.finish" => {
                let me = asks.account()?;
                let input: KeepPasskey = input::read(input)?;
                let question =
                    input.secret.as_deref().map(|secret| self.going(me, secret, "passkey.create")).transpose()?;
                let name = credentials::passkey_name(question.as_ref(), &input.name)?;
                passkeys::check_size(&input.credential)?;
                let new = self.passkey(|| {
                    let made = match self.access.attempts.take(&input.attempt, &site, now)? {
                        What::Another { session, made } if Some(session) == me.session_id() => made,
                        _ => return Err(passkeys::too_late()),
                    };
                    passkeys::new_one(&site, &made, input.credential, name)
                })?;
                let (secret, opening) = request.opening(asks)?;
                let key =
                    self.write_credentials(|tx, out| credentials::add(tx, out, me, &new, &opening, now), |_| None)?;
                let _ = self.cookie.set(secret);
                let answer = json(key);
                if let Some(question) = question {
                    self.access.questions.finish(&question, answer.clone(), Clock.now());
                }
                answer
            }
            "passkey.update" => {
                let me = asks.account()?;
                let input: UpdatePasskey = input::read(input)?;
                let name = text::name(&input.name).map_err(|e| e.at("name"))?;
                json(self.db.write(
                    |tx, _| credentials::rename(tx, me, Some(site.host()), input.passkey_id, &name, now),
                    |_| {},
                )?)
            }
            "passkey.delete" => {
                let me = asks.account()?;
                let input: DeletePasskey = input::read(input)?;
                json(self.write_credentials(
                    |tx, out| credentials::remove(tx, out, me, Some(site.host()), input.passkey_id, now),
                    |_| Some(Revoked::Passkey { me, id: input.passkey_id }),
                )?)
            }
            "auth.logout" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                let current = self.write_credentials(
                    |tx, out| session::logout(tx, out, me),
                    |_| {
                        Some(match &me.with {
                            With::Session(session) => Revoked::Session(session.id),
                            With::Token(key) => Revoked::AccountToken { account: me.id, id: key.id },
                        })
                    },
                )?;
                if current {
                    let _ = self.cookie.set(String::new());
                }
                json(Done {})
            }
            _ => Err(unavailable()),
        }
    }

    pub(super) async fn registration(
        &self,
        asks: &Asks,
        op: Row,
        input: Value,
        request: &Request,
        key: &Key,
    ) -> Result<Value> {
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        match op.id {
            "invite.start" | "invite.use_provider" => {
                let provider = op.id == "invite.use_provider";
                if provider {
                    self.provider()?;
                }
                let invited = Invited::of(&input::read(input)?)?;
                self.may_join(key, &invited).await?;
                self.db.read(|tx| session::free_handle(tx, &invited.handle, Clock.now()))?;
                if provider {
                    let aim = oidc::Aim::Join { workspace: key.address.as_str().into(), id: key.id, invited };
                    return self.begin_provider(asks, request, &site, aim);
                }
                json(invited.start(&self.access.attempts, request.whose(asks), key.id, &site, Clock.now())?)
            }
            "invite.finish" => {
                let (invited, uid, way) = self.passkey(|| {
                    Invited::finish(&self.access.attempts, key.id, &site, input::read(input)?, Clock.now())
                })?;
                let account = self.register(key, invited, uid, way, request.opening(asks)?, None).await?;
                #[cfg(feature = "worker-checks")]
                self.signed_in(account.id, "passkey");
                json(account)
            }
            _ => Err(unavailable()),
        }
    }

    async fn may_join(&self, key: &Key, invited: &Invited) -> Result<()> {
        self.call(key, Command::MayJoin { hash: invited.token, handle: invited.handle.clone() }).await
    }

    pub(super) async fn register(
        &self,
        key: &Key,
        invited: Invited,
        uid: Uid,
        way: Way,
        (secret, opening): (String, Opening),
        bound: Option<&SignedIn>,
    ) -> Result<Account> {
        // The Server turn excludes competing joins, bot changes and cancellations while the
        // workspace rechecks the invitation and we commit the account. No remote I/O in SQLite.
        self.may_join(key, &invited).await?;
        self.arm(false).await?;
        let Invited { token, handle, name } = invited;
        let account = self.write_credentials(
            |tx, out| {
                let now = Clock.now();
                if !same_session(tx, bound, now)? {
                    return Err(moot_server::identity::sign_in_first().into());
                }
                session::free_handle(tx, &handle, now)?;
                lifecycle::mark(tx, key, true)?;
                session::add_person(tx, out, (uid, &handle, &name), false, &way, &opening)
            },
            |_| None,
        )?;
        // If interrupted, the new credential still works. A lost Join reply leaves the projection dirty;
        // if Join never committed, the person may sign in and open the invitation again.
        self.join(key, token, moot_server::membership::Person::of(&account, uid)).await?;
        let _ = self.cookie.set(secret);
        Ok(account)
    }

    async fn setup(&self, asks: &Asks, request: &Request, site: &Site, input: FinishPasskey) -> Result<Value> {
        let now = Clock.now();
        let called = text::name(&input.name).map_err(|e| e.at("name"))?;
        passkeys::check_size(&input.credential)?;
        let (workspace_name, address, token, uid, handle, name, new) = self.passkey(|| {
            let What::Setup { workspace_name, address, token, person } =
                self.access.attempts.take(&input.attempt, site, now)?
            else {
                return Err(passkeys::too_late());
            };
            let Person { uid, handle, name, made } = person;
            let new = passkeys::new_one(site, &made, input.credential, called)?;
            Ok((workspace_name, address, token, uid, handle, name, new))
        })?;
        let (secret, opening) = request.opening(asks)?;
        self.arm(false).await?;
        let (account, pending) = self.write_credentials(
            |tx, out| {
                self.access.keys.check_setup(tx, token)?;
                let way = Way::Passkey(Box::new(new));
                let account = session::add_person(tx, out, (uid, &handle, &name), true, &way, &opening)?;
                self.access.keys.finish_setup(tx, out, account.id, now)?;
                let pending = lifecycle::reserve(tx, account.id, &workspace_name, &address, now, None)?;
                Ok((account, pending))
            },
            |_| None,
        )?;
        // If a remote reply is lost, the account and reservation stand. The alarm can finish it.
        let _ = self.cookie.set(secret);
        #[cfg(feature = "worker-checks")]
        self.signed_in(account.id, "passkey");
        self.sync(&pending).await?;
        let workspace =
            self.call::<Option<MyWorkspace>>(&pending.key, Command::Mine(uid)).await?.ok_or_else(unavailable)?;
        json(SetupDone { account, workspace })
    }
}
