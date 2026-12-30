//! What a program asked for and a person has to say yes to: contract.md, section 1, "A person says yes". In memory only, because what is
//! kept here can be a secret. After a restart all are over. What a question means is in `ops/allow.rs`.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};

use moot_api::{About, ApiError, AskedHow, AskedWith, ErrorCode, Time};
use serde_json::Value;

use crate::store::Uid;
use crate::{input::invalid, row::Row, secrets};

/// How long a question is open, and how long its answer is there once somebody pressed Allow or No.
const OPEN: i64 = 10 * 60_000;
/// How many one token or session has open at the same time.
const MOST: usize = 5;

/// What asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Session(i64),
    /// The user it acts as, and the workspace that both are in. The hash tells it from a later one that got the same id.
    Token {
        id: i64,
        hash: [u8; 32],
        user: i64,
        workspace: i64,
    },
    /// One of the server, and the account it acts as.
    AccountToken {
        id: i64,
        hash: [u8; 32],
        account: i64,
    },
}

/// A restored Worker workspace has a different incarnation or generation, even at the same address.
#[cfg(target_arch = "wasm32")]
pub type WorkspaceKey = crate::store::lifecycle::Key;
#[cfg(not(target_arch = "wasm32"))]
pub type WorkspaceKey = i64;

#[derive(Clone)]
pub struct Workspace {
    pub key: WorkspaceKey,
    #[cfg(not(target_arch = "wasm32"))]
    pub address: std::sync::Arc<str>,
    #[cfg(target_arch = "wasm32")]
    pub role: moot_api::Role,
    #[cfg(target_arch = "wasm32")]
    pub membership: crate::store::lifecycle::Membership,
    /// A role change is for this account, even if a different one takes its handle or user id.
    #[cfg(target_arch = "wasm32")]
    pub role_target: Option<Uid>,
}

impl Workspace {
    pub fn address(&self) -> &str {
        #[cfg(not(target_arch = "wasm32"))]
        {
            &self.address
        }
        #[cfg(target_arch = "wasm32")]
        {
            &self.key.address
        }
    }
}

/// Where it stands.
#[derive(Clone)]
pub enum State {
    Open,
    /// Somebody said yes in this session, and now its browser does the thing.
    Going(i64),
    /// It is being done right now.
    Running,
    No,
    Done(Result<Value, ApiError>),
}

impl State {
    pub fn is_answered(&self) -> bool {
        matches!(self, Self::No | Self::Done(_))
    }
}

/// What a page showed, to see whether it is still so when somebody presses Allow.
pub type Seen = Vec<String>;

#[derive(Clone)]
pub struct Question {
    /// Of the secret in the link. The question is known by it here.
    pub link: [u8; 32],
    /// Of the secret that who asked sends back.
    secret: [u8; 32],
    pub open_url: String,
    /// Whose yes it needs.
    pub uid: Uid,
    pub by: By,
    /// Of the token that asked, which may have ended by the time of the answer.
    bearer: Option<[u8; 32]>,
    pub asked_with: Option<AskedWith>,
    pub how: AskedHow,
    pub from: IpAddr,
    pub op: Row,
    /// The id of the workspace, and its address. `None`: it is about the server.
    pub workspace: Option<Workspace>,
    /// What came, with the defaults filled in.
    typed: Value,
    /// The same with ids in the place of names.
    pub input: Value,
    pub target_id: Option<i64>,
    pub about: About,
    pub asked_at: Time,
    pub expires_at: Time,
    /// Until when it is kept: longer than `expires_at` once it is answered.
    ends: Time,
    pub state: State,
    /// The session that showed at the login provider, for this question, who it is.
    pub proved: Option<i64>,
    /// For who has nothing to show: with a passkey it stands in the attempt.
    pub(crate) seen: VecDeque<(i64, Seen)>,
}

/// All of it that whoever asks has to say.
pub struct New {
    pub uid: Uid,
    pub by: By,
    pub bearer: Option<[u8; 32]>,
    pub asked_with: Option<AskedWith>,
    pub how: AskedHow,
    pub from: IpAddr,
    pub op: Row,
    pub workspace: Option<Workspace>,
    pub typed: Value,
    pub input: Value,
    pub target_id: Option<i64>,
    pub about: About,
}

impl Question {
    /// Whether this input is the one of the question: field by field as it was typed, or with the id that stands for it.
    pub fn is_about(&self, input: &Value) -> bool {
        let (Some(typed), Some(ids), Some(input)) = (self.typed.as_object(), self.input.as_object(), input.as_object())
        else {
            return false;
        };
        let names = typed.keys().chain(ids.keys()).chain(input.keys());
        let mut each = names.filter(|name| *name != "question");
        each.all(|name| {
            let of = |all: &serde_json::Map<String, Value>| all.get(name).cloned().unwrap_or_default();
            [of(typed), of(ids)].contains(&of(input))
        })
    }

    /// What who asked hears of it. `question`: the secret itself, which is kept nowhere.
    pub fn answer(&self, question: &str) -> Result<Value, ApiError> {
        match &self.state {
            State::Done(answer) => answer.clone(),
            State::No => Err(ApiError::new(ErrorCode::Forbidden, "Somebody said no to this in the browser.")),
            State::Open | State::Going(_) | State::Running => Err(self.needs_person(question)),
        }
    }

    fn needs_person(&self, question: &str) -> ApiError {
        let text = "Somebody has to say yes to this in the browser. Open the link, or give it to them. Then send the same again, with \
                    question.";
        ApiError {
            open_url: Some(self.open_url.as_str().into()),
            question: Some(question.into()),
            expires_at: Some(self.expires_at),
            about: Some(Box::new(self.about.clone())),
            ..ApiError::new(ErrorCode::NeedsPerson, text)
        }
    }
}

#[derive(Default)]
pub struct Questions {
    all: Mutex<Vec<Question>>,
    #[cfg(target_arch = "wasm32")]
    until: std::cell::Cell<i64>,
}

impl Questions {
    /// Looks at those that are not over, and at no other.
    fn with<T>(&self, now: Time, look: impl FnOnce(&mut Vec<Question>) -> T) -> T {
        let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|one| now.0 < one.ends.0);
        let result = look(&mut all);
        // Answers have their own deadline. Don't scan questions on unrelated requests.
        #[cfg(target_arch = "wasm32")]
        self.until.set(all.iter().map(|one| one.ends.0).max().unwrap_or(0));
        result
    }

    #[cfg(target_arch = "wasm32")]
    pub fn memory_until(&self) -> i64 {
        self.until.get()
    }

    /// Only unanswered questions can end with their requester. A running operation can
    /// revoke its own requester and must still be able to leave its answer.
    #[cfg(target_arch = "wasm32")]
    pub fn retire(&self, now: Time, ended: impl Fn(&Question) -> bool) -> std::collections::HashSet<[u8; 32]> {
        self.with(now, |all| {
            let mut links = std::collections::HashSet::new();
            all.retain(|one| {
                if matches!(one.state, State::Open | State::Going(_)) && ended(one) {
                    links.insert(one.link);
                    return false;
                }
                true
            });
            links
        })
    }

    /// Keeps a new one. `address`: where people open moot. The error says where somebody answers it.
    pub fn ask(&self, address: &str, new: New, now: Time) -> Result<ApiError, ApiError> {
        let (link, secret) = (secrets::secret()?, secrets::secret()?);
        let ends = Time(now.0 + OPEN);
        let New { uid, by, bearer, asked_with, how, from, op, workspace, typed, input, target_id, about } = new;
        let question = Question {
            link: secrets::hash(&link),
            secret: secrets::hash(&secret),
            open_url: format!("{address}/account/allow#{link}"),
            uid,
            by,
            bearer,
            asked_with,
            how,
            from,
            op,
            workspace,
            typed,
            input,
            target_id,
            about,
            asked_at: now,
            expires_at: ends,
            ends,
            state: State::Open,
            proved: None,
            seen: VecDeque::new(),
        };
        let answer = question.needs_person(&secret);
        self.with(now, |all| {
            let open = all.iter().filter(|one| one.by == by && !one.state.is_answered());
            // In the order in which they were asked.
            let mut until = open.map(|one| one.ends.0);
            if let Some(first) = until.next()
                && until.count() + 1 >= MOST
            {
                let seconds = u32::try_from((first - now.0).div_euclid(1000) + 1).unwrap_or(u32::MAX);
                let text = format!("There are already {MOST} open questions. Answer one, or wait.");
                return Err(ApiError { retry_after: Some(seconds), ..ApiError::new(ErrorCode::RateLimited, text) });
            }
            all.push(question);
            Ok(answer)
        })
    }

    /// The one that this secret belongs to, for the key that asked it and for no other.
    pub fn asked(&self, question: &str, by: Option<By>, bearer: Option<[u8; 32]>, now: Time) -> Option<Question> {
        let secret = secrets::hash(question);
        let theirs = |one: &&Question| match by {
            Some(by) => one.by == by,
            // Their token has ended meanwhile, and what it asked for can be why.
            None => one.state.is_answered() && one.bearer.is_some() && one.bearer == bearer,
        };
        self.with(now, |all| all.iter().find(|one| one.secret == secret).filter(theirs).cloned())
    }

    /// Whether a token that lets nobody in any more can still fetch an answer.
    pub fn waits_for(&self, bearer: &[u8; 32], now: Time) -> bool {
        self.with(now, |all| all.iter().any(|one| one.state.is_answered() && one.bearer.as_ref() == Some(bearer)))
    }

    /// The one that a link leads to, for the person whose yes it needs and for nobody else.
    pub fn behind(&self, link: &str, uid: &Uid, now: Time) -> Option<Question> {
        self.by_link(&secrets::hash(link), uid, now)
    }

    /// Look up the current state by the hash kept for a provider callback.
    pub fn by_link(&self, link: &[u8; 32], uid: &Uid, now: Time) -> Option<Question> {
        self.with(now, |all| all.iter().find(|one| one.link == *link && one.uid == *uid).cloned())
    }

    /// Changes one that is still there.
    pub fn change<T>(&self, link: &[u8; 32], now: Time, how: impl FnOnce(&mut Question) -> T) -> Option<T> {
        self.with(now, |all| all.iter_mut().find(|one| one.link == *link).map(how))
    }

    /// Claim the state we actually saw. A competing press cannot take a browser's next step,
    /// even if both started with valid proofs while the question was still open.
    pub(crate) fn claim(&self, question: &Question, now: Time) -> Result<(), ApiError> {
        self.change(&question.link, now, |one| {
            match (&question.state, &one.state) {
                (State::Open, State::Open) => {}
                (State::Going(ours), State::Going(current)) if ours == current => {}
                _ => return Err(page_over()),
            }
            one.state = State::Running;
            one.ends = Time(now.0 + OPEN);
            Ok(())
        })
        .ok_or_else(page_over)?
    }

    /// A page can withdraw an unanswered request, but only the press holding the claim
    /// can give up a running one before dispatch. Neither can erase an answer.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn end_request(&self, link: &[u8; 32], claimed: bool, now: Time) {
        self.with(now, |all| {
            all.retain(|one| {
                one.link != *link || one.state.is_answered() || matches!(one.state, State::Running) != claimed
            });
        });
    }

    /// Reopening after a failed lookup or changed preview must not extend the original deadline.
    pub(crate) fn resume(&self, link: &[u8; 32], next: State, now: Time) -> Result<(), ApiError> {
        self.with(now, |all| {
            let (at, one) = all
                .iter_mut()
                .enumerate()
                .find(|(_, one)| one.link == *link && matches!(one.state, State::Running))
                .ok_or_else(page_over)?;
            if now.0 >= one.expires_at.0 {
                // The Running claim outlived the question. Drop it now, even if the clock moves back.
                all.remove(at);
                return Err(page_over());
            }
            one.ends = one.expires_at;
            one.state = next;
            Ok(())
        })
    }

    /// The answer, for another 10 minutes from now.
    pub fn done(&self, link: &[u8; 32], answer: State, now: Time) {
        self.change(link, now, |one| {
            one.state = answer;
            one.ends = Time(now.0 + OPEN);
        });
    }
}

/// To who asked, for one that is not there any more, or not theirs.
pub fn over() -> ApiError {
    let text = "This question is over. It may have been done: look first, and then ask again without question.";
    ApiError::new(ErrorCode::Gone, text).at("question")
}

/// The same for the page.
pub fn page_over() -> ApiError {
    ApiError::new(ErrorCode::Gone, "This question is over. Ask again from where you came.")
}

pub fn another() -> ApiError {
    invalid("This belongs to another question.").at("question")
}
