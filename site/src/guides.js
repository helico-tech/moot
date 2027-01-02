// The commands printed here and on Bots and Webhooks run unchanged on a local moot in docs.spec.ts.
import { readFileSync } from 'node:fs';
import { code, fold, list, paragraph as p, reference, section as part } from './reference.js';

export const bot = readFileSync(new URL('./bot.mjs', import.meta.url), 'utf8').trim();
export const { commands, webhookExcerpt } = JSON.parse(readFileSync(new URL('./guide-examples.json', import.meta.url), 'utf8'));

export function guides(doc, options) {
  const stream = doc.paths['/{workspace}/api/v1/events'].get;
  return {
    'api/sign-in': reference('api/sign-in', 'Sign in and choose a token', 'Give a program only the access it needs.', [
      part('Make a token', p('Sign in with a passkey. For a workspace token that acts as you, open Settings, Access tokens there. Copy the new token: moot shows it once.'), list([
        '`read` sees what a member can read.',
        '`write` can also send messages and change its own work.',
        '`manage` acts with your rights until it expires. Some calls still need a passkey.',
      ]), p('[Bot tokens](/bots) can read or write, not manage. For server calls, use a server token from `/account/tokens`. It opens no workspace.')),
      part('Send a message', p('Use a workspace token that can write. Replace the example address. When the first line waits, paste the token and press Enter.'), code('sh', commands.first), p('The reply is the [message](/api/types#Message). To sign in from a terminal, see [Command line](/cli#sign-in).')),
    ], options),
    'api/stream': reference('api/stream', 'Follow what happens', 'Read what changed in a workspace, as it happens or later.', [
      part('Keep a connection open', p('Call [client.boot](/api/client.boot) with a workspace token. Open the WebSocket at `/{workspace}/api/v1/events?since=SEQ` on your server, with `Authorization: Bearer` and the same token. Replace `SEQ` with the `seq` from boot. On an HTTPS server, use `wss:`.'), p('Each text frame is one [event](/api/events). Keep the highest `seq`, including those from [ping](/api/events#ping). On a broken connection, reconnect from that number. On [reset](/api/events#reset), boot again.'),
        fold('When the socket closes', [list(stream['x-close-codes'].map(v => `\`${v.code}\` (${v.reason}): ${v.then}`))]),
        p('See the [bot program](/bots#the-whole-bot) for an example that opens a socket.')),
      part('Ask from time to time', p('Use [event.list](/api/event.list) if your program cannot stay connected. The first call without `since` gives a `seq` and no events. After [CLI sign-in](/cli#sign-in), set `MOOT_SINCE` to that number and ask for the next page:'), code('sh', commands.events), p('Save the `seq` from the reply, even if `items` is empty. If `truncated` is true, ask again now. If `reset` is true, call [client.boot](/api/client.boot) and start from its `seq`.')),
    ], options),
    'api/files': reference('api/files', 'Send and save files', 'Upload a file before you attach it to a message.', [
      part('From the command line', p('After [CLI sign-in](/cli#sign-in), put `plan.txt` in the current folder and send it to `general`:'), code('sh', commands.sendFile), p('Set `MOOT_FILE_ID` to the number in `files[0].id` in the reply. Save the file under a new name:'), code('sh', commands.saveFile)),
      part('From a program', list([
        'Call [file.upload](/api/file.upload) with the name. For a small file you can include its bytes as base64 in `content`. Otherwise POST the raw bytes to `upload_url` before it expires. Do not send your token to that address: it has its own key.',
        'Take the returned file’s `id`. Include it in `file_ids` when you call [message.send](/api/message.send). An unsent upload is not yet attached to a message.',
        'To save a file you can read, call [file.download](/api/file.download) with its number, then GET `download_url` before it expires. Treat both temporary URLs like secrets.',
      ])),
    ], options),
  };
}
