// Temporary for M5.9-01: use the actual functions verbatim, not another implementation of the operations.
// A checkout layout change must fail this proof, not silently leave a stale generated file in use.
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';

export function select(src, out) {
  function from(file) {
    const source = readFileSync(`${src}/${file}.rs`, 'utf8');
    const section = (start, end) => {
      const a = source.indexOf(start), b = source.indexOf(end, a + 1);
      if (a < 0 || a !== source.lastIndexOf(start) || b <= a) throw Error(`Check ${file}.rs at ${start}`);
      return source.slice(a, b);
    };
    return (...items) => items.map(item => {
      if (Array.isArray(item)) return section(...item);
      const declarations = [...source.matchAll(new RegExp(`^(?:pub(?:\\(super\\))? )?(?:async )?fn ${item}(?:<[^>]+>)?\\(`, 'gm'))];
      if (declarations.length !== 1) throw Error(`Check ${file}.rs: ${item}`);
      return section(declarations[0][0], '\n}') + '\n}';
    }).join('\n');
  }
  const save = (file, ...parts) => writeFileSync(`${out}/${file}.rs`, parts.join('\n') + '\n');
  copyFileSync(`${src}/ops/event.rs`, `${out}/event.rs`);
  save('passkeys', from('passkeys')(
    ['use serde::de::DeserializeOwned;', '\n\n#[cfg(not(target_arch'],
    ['const ATTEMPT:', '#[cfg(not(target_arch'],
    ['pub enum What {', '    /// For the yes to one question']), '}', from('passkeys')(
    ['pub struct Person {', 'impl Whose {']), 'impl Whose {', from('passkeys')(
    ['    pub fn of(cx:', '    connections: Mutex<']), '}\nimpl Attempts {', from('passkeys')(
    ['    pub fn add(&self, whose:', '/// For whatever needs a passkey'], 'too_late',
    ['fn against(', '/// Our side is wrong'], ['fn options(', '/// For one that is not known'], 'unknown'));
  save('identity', 'pub use moot_server::identity::{Asks, Caller, SignedIn, With, OpenSession, Key, no_workspace};', from('session')(
    ['pub struct Opening {', '    /// A sign-in never makes a new account.']), '}',
    from('auth')(['impl Opening {', '/// What somebody can show again']),
    from('session')(['pub enum Way {', '/// Makes an account with its way in'], 'add_person',
      ['pub struct Assertion {', 'pub fn list('], 'logout', 'end'));
  save('cookies', 'impl Browser {', from('auth')(
    ['    pub fn keep(&self, session:', '    /// What another call for the same browser']), '}',
    from('auth')('set_cookie', 'text', 'signed_in', ["fn cookie<'a>", '/// Whether it says that it comes from here']));
  save('context', 'impl Cx {', from('ops/mod')(
    ['    pub fn account(&self)', '    /// The address that was asked'], ['    pub fn caller(&self)', '    fn actor(']), '}');
  // Stop where native setup starts opening a workspace. Hand that work to a second object after commit.
  save('setup', from('ops/setup')(['pub async fn start(', '    server.step().await;']),
    'Ok(SetupDone { account, uid, workspace_name, address })\n}', from('ops/setup')('check'));
  save('login', from('ops/auth')('start', 'finish', 'show_passkey', 'logout'));
  save('message', from('ops/message')(['pub async fn send(', 'pub async fn list('], 'show'),
    'mod history { use super::*;', from('ops/history')('send', 'is_again', 'show', 'gone', 'root'), '}',
    from('ops/chat')('can_write', 'is_in', 'open'));
  save('accounts', from('store/accounts')(
    ['pub(super) const SESSION:', '/// A sign-in link'], ['pub const SESSIONS:', '/// What a workspace knows'],
    ['pub struct NewAccount', 'pub fn add_account'], 'add_account', 'account', 'account_of', 'has_accounts',
    'add_setup_link', 'is_setup_link', 'remove_setup_link',
    'add_session', 'session', 'renew_session', 'end_session', 'remove_sign_in_links_of', 'end_old_sessions'),
    from('store/passkeys')('add_passkey', ['pub struct Known {', '/// The one with this id'], 'known_passkey', 'use_passkey'),
    from('store/account_tokens')('remove_account_token'));
  save('comparison', from('store/bind')(['pub fn comparison(value: i64) -> String', '#[cfg(not(target_arch = "wasm32"))]']));
  save('channels', from('store/people')('id_in'), from('store/channels')(
    'workspace', 'set_place', 'name_workspace', 'add_channel', 'add_member', 'dm_key', 'dm', 'readable', 'can_read',
    ['pub struct Door {', '/// Without the counts'], 'door', 'find'),
    from('store/people')(['pub struct NewUser', '/// Everyone who has'], 'user', 'find_user', 'no_user', 'user_of_account', 'role_of', 'role_text'));
  save('files', from('store/files')(['macro_rules! file_json', 'pub(super) use file_json'],
    ['const AVATAR:', 'pub(super) fn with_url'], 'with_url', 'file_url', 'attach', 'is_upload_of'));
  save('messages', from('store/messages')(['const MESSAGE:', 'pub fn edit_message'], 'set_mentions', 'thread_of',
    'message_with_nonce', 'message', 'message_for'));
  save('events', from('store/events')(['pub struct Sent {', '/// What a write leaves behind'],
    ['pub struct Frame {', '/// How long an event stays'], 'newest_seq', 'events_after'));
}
