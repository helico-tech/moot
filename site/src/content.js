// The words of the site. Commands come from README.md, deploy/ and the newest release.
import { readFileSync } from 'node:fs';
import { highlight } from './highlight.js';
import { scene } from './scenes.js';
import { monthly, free, table } from './costs.js';
import { android, iphone, mac, windows } from './install.js';

export const repo = 'https://github.com/helico-tech/moot';
// On main this is the newest release: only the release script changes it.
const version = readFileSync(new URL('../../Cargo.toml', import.meta.url), 'utf8').match(/^version = "(.+)"/m)[1];
const blob = `${repo}/blob/main`, down = `${repo}/releases/download/v${version}/moot-${version}`;
const cmd = (text, language = 'sh') => `<div class="cmd"><pre><code>${highlight(text.replaceAll('{version}', version), language)}</code></pre><button data-copy class="js">Copy</button></div>`;
const code = (text, language) => `<div class="cmd plain"><pre><code>${highlight(text, language)}</code></pre></div>`;
export const to = (page, text) => `<a href="/${page}">${text}</a>`;
export const shot = (file, alt, w, h, first) => `<picture><source media="(prefers-color-scheme: dark)" srcset="/img/${file}-dark.png"><img class="shot ${file}" src="/img/${file}-light.png" alt="${alt}" width="${w}" height="${h}"${first ? ' fetchpriority="high"' : ' loading="lazy"'}></picture>`;
export const tabs = (name, list) => `<div class="tabs" data-tabs><div class="tablist js" role="group" aria-label="${name}">${list.map(([t], i) => `<button data-tab="${i}" aria-pressed="${!i}">${t}</button>`).join('')}</div>${list.map(([, html], i) => `<div data-panel="${i}"${i ? ' hidden' : ''}><p class="nojs"><b>${list[i][0]}</b></p>${html}</div>`).join('')}</div>`;
const facts = list => `<dl class="facts">${list.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>`;
const unpack = os => `curl -fL ${down}-${os}.tar.gz | tar -xz`;

const quick = [
  ['Docker', 'docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo', 'A made-up team to look around in. Then open localhost:8484. Ctrl+C stops it, and nothing is kept.'],
  ['Mac', `${unpack('aarch64-macos')} &&\n  ./moot-{version}-aarch64-macos/moot serve --demo`, 'The same demo without Docker, on a Mac with Apple silicon. Then open localhost:8484.'],
  ['Linux', `${unpack('x86_64-linux')} &&\n  ./moot-{version}-x86_64-linux/moot serve --demo`, 'The same demo without Docker. On ARM, use aarch64-linux. Then open localhost:8484.'],
  ['Cloudflare', null, 'Your own moot, without a server. It takes about ten minutes, and needs Cloudflare’s $5 plan.'],
];
export const quickstart = () => tabs('Ways to start', quick.map(([name, command, hint]) => [name, command ? `${cmd(command)}<p>${hint}</p>` : `<p>${hint}</p><p><a class="btn" href="/cloudflare">See the steps for Cloudflare</a></p>`]));
const mcp = 'read -rs MOOT_TOKEN\nclaude mcp add --transport http moot \\\n  https://chat.example.com/stroopwafel/mcp \\\n  --header "Authorization: Bearer $MOOT_TOKEN"';
export const not = [
  ['Calls and screen sharing', 'Paste a link to a call.'], ['Passwords', 'You sign in with a passkey.'],
  ['End-to-end encryption', 'The server can read what is on it, so run one you trust.'], ['Apps from a store', '<a href="/app">Install the web app</a> from your browser.'],
  ['Channels shared between workspaces', 'Invite people to the workspace, with the same account.'], ['Plugins', 'Bots, webhooks and an API.'],
];

// What is in one moot: the accounts, and a workspace for each group.
const face = name => `<img class="face" src="/img/face-${name}.png" width="34" height="34" alt="">`;
const letters = (text, colour) => `<span class="face" style="background:${colour}" aria-hidden="true">${text}</span>`;
const space = (name, address, channels, faces, you) => `<li><h3>${name}</h3><code>/${address}</code><p class="chans">${channels.map(c => `<span># ${c}</span>`).join('')}</p><p class="faces">${faces}</p><p class="you">${you}</p></li>`;
export const instance = `<figure class="instance"><figcaption><b>Your moot</b><code>chat.example.com</code></figcaption><p class="accounts">${face('sanne')}<span><b>Sanne has one account</b>One passkey opens every workspace that Sanne is in.</span></p><ul>${[
  space('Stroopwafel Software', 'stroopwafel', ['general', 'deploys', 'platform'], face('sanne') + face('daan') + face('priya') + face('bram') + letters('+6', '#4d5059'), 'Sanne is the <b>owner</b>'),
  space('Canal Rowing Club', 'rowing', ['general', 'boats'], face('sanne') + face('daan') + letters('VL', '#2c7a58'), 'Sanne is a <b>member</b>'),
  space('Client project', 'client', ['general', 'planning'], face('bram') + face('priya') + letters('TK', '#9a4570'), 'Sanne <b>isn’t in it</b>, and can’t read it'),
].join('')}</ul></figure>`;
const trialTag = '<span class="tag">Experimental</span>';
const trial = '<b>This is experimental.</b>';
export const stores = `<div class="stores"><div><h3>Messages and accounts</h3><ul><li><b>SQLite</b><span class="tag on">Standard</span><p>A file on your disk. Nothing to install.</p></li><li><b>Postgres 17</b><p>When you already run one.</p></li></ul></div><div><h3>Files</h3><ul><li><b>A folder</b><span class="tag on">Standard</span><p>On the same disk.</p></li><li><b>AWS S3</b>${trialTag}<p>A private bucket.</p></li><li><b>Azure Blob Storage</b>${trialTag}<p>A private container.</p></li></ul></div></div>`;

export const pages = {
  why: {
    nav: 'Why moot', title: 'Why moot', topic: 'What we care about, and what we leave out.',
    sections: [
      ['A place to meet', '<p>A moot was a meeting where the people of a place talked things over and decided. That is what this is for: a team, in a place of its own.</p>'],
      ['It’s yours', '<p>You choose where it runs. Your messages stay there, and never pass through us. You need no account with us, and we sell nothing.</p>'],
      ['You know it already', '<p>Channels, threads, direct messages, reactions, files and search, where you expect them. Nobody needs a course to say good morning.</p>'],
      ['Agents are users too', `<p>A bot has a name, a place in the channel and rights that you choose. It uses the same actions as you. What gives somebody power still needs a person.</p>`],
      ['Small on purpose', `<p>A new idea has to earn its place. This is what moot doesn’t do, and what to do instead:</p><dl class="not">${not.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>`],
    ],
  },
  start: {
    nav: 'Get started', title: 'Get started', topic: 'From a first look to a moot with your team in it.',
    sections: [
      ['Just looking?', `<p>This starts a demo with a made-up team. Pick who you want to be.</p>${quickstart()}`],
      ['1. Start your own', `<p>This one keeps what you write. It’s empty until you set it up.</p>${tabs('How to start', [
        ['Docker', `${cmd('docker run -d --name moot -p 127.0.0.1:8484:8484 \\\n  -v moot-data:/data ghcr.io/helico-tech/moot')}<p>Give it a second, then ask for the setup link:</p>${cmd('docker exec moot moot setup-link')}`],
        ['Mac', `${cmd(`${unpack('aarch64-macos')}\n./moot-{version}-aarch64-macos/moot serve`)}<p>In a second terminal, in the same folder:</p>${cmd('./moot-{version}-aarch64-macos/moot setup-link')}`],
        ['Linux', `${cmd(`${unpack('x86_64-linux')}\n./moot-{version}-x86_64-linux/moot serve`)}<p>In a second terminal, in the same folder:</p>${cmd('./moot-{version}-x86_64-linux/moot setup-link')}`],
        ['A server', `<p>You need a Linux server with Docker, and a name that points to it. Copy <a href="${blob}/deploy/compose/docker-compose.yml">docker-compose.yml</a> to an empty folder there. In that folder:</p>${cmd('echo MOOT_HOST=chat.example.com > .env\ndocker compose up --wait --wait-timeout 60 &&\n  docker compose exec moot moot setup-link')}<p>Caddy comes with it, and gets the HTTPS certificate.</p>`],
        ['Cloudflare', `<p>No server and no terminal. ${to('cloudflare', 'Follow the steps for Cloudflare')}.</p>`],
      ])}`],
      ['2. Make your account', `<div class="beside"><div><p>Open the setup link. Name your workspace, fill in your name and press <b>Make a passkey</b>.</p><p>You are now the owner. The link doesn’t work a second time.</p><p>A passkey belongs to one address. One made at localhost doesn’t work at chat.example.com, so choose the final address before you invite a team.</p></div>${shot('setup', 'The page “Set up moot”, with fields for the workspace, its address, your name and your handle, and the button “Make a passkey”', 520, 680)}</div>`],
      ['3. Bring your team', '<p>Press <b>Invite people</b> in the sidebar and send the link. Each person makes their own passkey. Then add a passkey on a second device of yours, so that losing one doesn’t lock you out.</p>'],
      ['Which place fits?', facts([
        ['Your computer', 'To try it, or for yourself. Only this computer can open it.'],
        ['Your server', 'For a team, on a machine you look after. You make the backups. <a href="/storage">Choose where the data goes</a>.'],
        ['Cloudflare', 'For a team, without a server. You can’t download a backup yet, and you can’t move between a server and Cloudflare.'],
        ['Kubernetes', `One server with its data on a volume. <a href="${blob}/deploy/helm/moot/README.md">Read how to install the chart</a>.`],
      ])],
    ],
  },
  cloudflare: {
    nav: 'Cloudflare', title: 'moot on Cloudflare', topic: 'Your own moot, without a server.',
    sections: [
      ['What you get', '<p>The same web app, command line, MCP and API, in your own Cloudflare account. Messages are in Durable Objects and files in a private R2 bucket. We can’t see either.</p>'],
      ['Put it there', `<p>You need a Cloudflare account on Workers Paid with R2 switched on, and a GitHub or GitLab account. It takes about ten minutes, mostly waiting.</p><ol><li>Open <a href="https://helico-tech.github.io/moot/key">the key page</a> and press <b>Make setup key</b>. Your browser makes the key, and the page can’t send it anywhere.</li><li>Choose the address. Without a domain it ends in <code>workers.dev</code>.</li><li>Press the button. Fill in the address as <code>MOOT_URL</code> and the key as <code>MOOT_SETUP_KEY</code>.</li><li>Wait for the first build.</li><li>Open <code>/setup</code> at your address, paste the key and make a passkey.</li></ol><p><a class="btn" href="https://deploy.workers.cloudflare.com/?url=https://github.com/helico-tech/moot-cloudflare">Deploy to Cloudflare</a></p>`],
      ['What it costs', `<p>moot is free. Cloudflare charges for its plan: $5 a month for your whole account, not for each person.</p>${monthly}<p>That is an estimate for a made-up team that works eight to ten hours a day, every day of the month, and it leaves out what else runs in your account. moot sleeps when nobody has it open. If it never slept, add $12.50.</p>`],
      ['Does it fit in the Free plan?', `<p>By our sums, a team of three does. A team of twenty doesn’t. When a daily limit is reached, moot stops until midnight UTC.</p>${free}<p>We haven’t tested moot on the Free plan yet, so use the $5 plan for a team.</p>${table}<p class="small">Calculated on 2 January 2027 from a measured sample of made-up work, with the prices and limits of that day. <a href="https://developers.cloudflare.com/workers/platform/pricing/">Cloudflare’s prices now</a>.</p>`],
      ['Updates', `<p>moot never updates itself. You take a new version with a change request in your own repository. <a href="${blob}/deploy/cloudflare/README.md#update">How to update</a>.</p>`],
    ],
  },
  app: {
    nav: 'App', title: 'Install it as an app', topic: 'moot is a progressive web app (PWA): your phone or computer installs it straight from your own address.',
    sections: [
      [null, tabs('Your device', [
        ['iPhone and iPad', iphone],
        ['Android', `${android}<p class="small">We haven’t tested moot on an Android phone yet.</p>`],
        ['Mac', `${mac}<p class="small">This needs macOS Sonoma or newer. With Chrome, press the install icon at the end of the address bar.</p>`],
        ['Windows and Linux', `${windows}<p class="small">In Edge, open the menu and choose More tools, Apps, Install this site as an app. In Firefox on Windows, press the web apps button in the address bar.</p>`],
      ])],
      ['What you get', '<ul><li>An icon of its own, and a window without the bars of a browser.</li><li>Notifications when somebody needs you, also when moot is closed.</li><li>All your workspaces in one app. You switch at the top left.</li><li>Nothing to update. The app is always as new as your moot.</li></ul>'],
      ['What it needs', `<p>An address with HTTPS. Cloudflare has that, and so has ${to('start', 'our set-up for a server')}. At <code>localhost</code> it works too, on that computer only.</p><p>It also needs a connection: moot doesn’t work offline. The app belongs to one address, so choose the final one before your team installs it.</p>`],
      ['Notifications', '<p>You turn them on once for each device, and for each workspace. In Settings you choose what you hear about: what is for you, every message, or nothing. The bell at the top of a channel sets that one apart.</p><p>On an iPhone and iPad they only work when moot is on the Home Screen. That is a rule of Apple.</p>'],
      ['Why not in an app store?', '<p>An app in a store would have to work with everybody’s moot, and would update when the store says so. This one comes from your own address, and needs no account with a store.</p>'],
      ['Remove it', '<p>Remove it as you do with any other app. Your account and your messages stay where they are.</p>'],
    ],
  },
  workspaces: {
    nav: 'Workspaces', title: 'Workspaces', topic: 'One moot holds several teams, each in a place of its own.',
    sections: [
      [null, instance],
      ['Your moot, and the workspaces in it', `<p>You run moot once, at one address. That is your server, or your Cloudflare account. In it you make a workspace for each team.</p>${facts([
        ['Your moot has', 'The address, the accounts of people with their passkeys, and the list of workspaces.'],
        ['A workspace has', 'Its own people, channels, messages, files, bots and webhooks. They are in a database of its own.'],
      ])}<p>Nothing is shared between two workspaces. A search looks in one, and a bot works in one.</p>`],
      ['Sign in once, then switch', `<p>You have one account and one passkey for all of them. Press the name at the top left to switch. A number says where somebody needs you.</p>${shot('switch', 'The menu at the top left, with two workspaces. Canal Rowing Club has one message for you, Stroopwafel Software two', 720, 376)}<p>Your handle is the same everywhere. Your name, picture and role can differ: the owner here can be a member there.</p>`],
      ['Make another one', `<p>Press the name at the top left, then <b>New workspace</b>. You choose its name and its address, such as <code>/rowing</code>. The address can’t change later, because links and webhooks use it.</p><p>Or do it in a terminal, with a token of your moot itself. You make that at <code>/account/tokens</code>, and it has to be one that may manage.</p>${cmd('moot login https://chat.example.com\nmoot workspace create "Canal Rowing Club" rowing')}`],
      ['Who may do what', facts([
        ['Server admin', 'Makes, deletes and restores workspaces, and helps people who lost their passkey. That gives no place inside a workspace: for that they need an invite too. They can make a link to sign in as somebody else, and the log shows it.'],
        ['Owner and admins', 'Look after one workspace: its people, bots, webhooks and invites.'],
        ['Members', 'Are in the workspaces they were invited to, and don’t see that there are others.'],
      ])],
      ['A workspace or a channel?', '<p>Make a workspace for another group of people: a second company, a client or a club. Make a channel for another subject. People can’t talk from one workspace to another.</p>'],
      ['Delete one', '<p>A server admin can delete a workspace, and says yes with a passkey. They can bring it back for 14 days. After that it’s gone.</p>'],
    ],
  },
  storage: {
    nav: 'Storage', title: 'Storage', topic: 'Start with nothing to set up. Use Postgres or a bucket when you want to.',
    sections: [
      [null, stores],
      ['Without any settings', '<p>moot keeps messages and accounts in SQLite, and files in a folder beside it. There is no database to install. Everything is in one data folder, and that folder is all you back up.</p><p>That is a good choice for most teams. Keep the folder on a disk of the machine itself, not on a network share or in a synced folder.</p>'],
      ['Choose something else', `<p>Messages and files are two separate choices. Choose before your team starts: <b>changing these settings later doesn’t move your data</b>, and there is no tool for that yet.</p><p>Put the settings in a file called <code>config.toml</code>. Passwords and keys each go in a file of their own, and here you only say where that is.</p>${tabs('Where to keep things', [
        ['Postgres', `${cmd('url = "https://chat.example.com"\n\ndatabase = "postgres"\npostgres_url_file = "/run/secrets/postgres-url"', 'toml')}<p>The file <code>postgres-url</code> has one line, with your own password in it:</p>${code('postgresql://moot:<password>@db.example.com/moot')}<p>You need Postgres 17, with an empty database for moot alone. Connect to it directly and over TLS, not through a pooler.</p>`],
        ['AWS S3', `${cmd('url = "https://chat.example.com"\n\nuploads = "s3"\nupload_prefix = "team-chat"\ns3_bucket = "example-team-uploads"\ns3_region = "eu-west-1"\ns3_access_key_id_file = "/run/secrets/aws-id"\ns3_secret_access_key_file = "/run/secrets/aws-key"', 'toml')}<p>${trial} Use a private bucket, and a prefix with nothing in it. Messages stay in SQLite, unless you choose Postgres too.</p>`],
        ['Azure', `${cmd('url = "https://chat.example.com"\n\nuploads = "azure"\nupload_prefix = "team-chat"\nazure_container = "team-uploads"\nazure_storage_account_name = "exampleteam"\nazure_storage_account_key_file = "/run/secrets/azure-key"', 'toml')}<p>${trial} Use a private container, and a prefix with nothing in it. Messages stay in SQLite, unless you choose Postgres too.</p>`],
      ])}`],
      ['Start it', `<p>First let moot check the file. This doesn’t connect to anything yet.</p>${cmd('moot config --config config.toml')}<p>The first time, moot has to prepare the new place. Add <code>--postgres-init</code> for Postgres and <code>--upload-init</code> for a bucket, or both:</p>${cmd('moot serve --config config.toml --postgres-init')}<p>When it says that it’s ready, stop it with Ctrl+C. From now on, always start it without the extra option:</p>${cmd('moot serve --config config.toml')}<p>Then ask for the setup link in a second terminal, with the same file:</p>${cmd('moot setup-link --config config.toml')}`],
      ['With Docker Compose', `<p>The same settings work there. You put <code>config.toml</code> and the secret files beside the Compose file, and switch them on in it. <a href="${blob}/deploy/compose/README.md#choose-storage-before-starting">Read the steps for Compose</a>.</p>`],
      ['How sure are we?', facts([
        ['SQLite and a folder', 'What moot uses when you choose nothing.'],
        ['Postgres 17', 'Supported. One moot per database.'],
        ['S3 and Azure', 'Experimental. We test with stand-ins for both, not yet with AWS and Azure themselves. Try it before you trust your files to it.'],
        ['Cloudflare', 'Nothing to choose. Messages go in Durable Objects and files in R2.'],
        ['Kubernetes', 'Our chart uses SQLite and a folder only.'],
      ])],
      ['Back it up', `<p>You make the backups, with the tools for the place you chose. Copy the messages and the files at the same moment, because one is no use without the other. Then try to restore them once. <a href="${blob}/docs/design/release.md#backup">What to back up</a>.</p>`],
      ['Every setting', `<p><a href="${blob}/docs/configuration.md">All settings</a>, also as environment variables and as options on the command line, and <a href="${blob}/docs/config.example.toml">an example file</a>.</p>`],
    ],
  },
  bots: {
    nav: 'Bots', title: 'Bots', topic: 'A program with a name and a place in the channel.',
    sections: [
      [null, scene('bot')],
      ['Make one', '<p>An admin makes the bot under Settings, Bots, and copies its token. Then add the bot to a channel, or let it join a public one itself.</p>'],
      ['The whole bot', `<p>It follows the events of your workspace over a WebSocket, and answers with a <code>POST</code>. This runs on Node 22 or newer, without a package. Any language that can do both works.</p>${cmd(readFileSync(new URL('./bot.mjs', import.meta.url), 'utf8').trim(), 'js')}`],
      ['Run it', `<p>Save it as <code>bot.mjs</code>. The first line waits for the token, so it doesn’t stay in the history of your shell.</p>${cmd('read -rs MOOT_TOKEN && export MOOT_TOKEN\nMOOT_URL=https://chat.example.com/stroopwafel node bot.mjs')}<p>Now mention it in the channel.</p>`],
      ['Miss nothing', '<p>Each event has a number, <code>seq</code>. Keep the highest one you have seen. When the connection breaks, connect again with it as <code>since</code>, and you get what you missed.</p><p>Does your program only run now and then? Ask <code>event.list</code> with the same number.</p>'],
      ['From a shell script', `<p>The command line does the same work for you: it connects, connects again and prints one line of JSON for each message that is for the bot.</p>${cmd('moot login https://chat.example.com/stroopwafel\nmoot watch --mentions\nmoot send platform "Priya until 08:00, then Daan." --thread 563')}`],
      ['What it may do', '<p>A bot starts in no channel. It joins public ones itself, and a person adds it to private ones. Its token can read, or read and write, never more.</p>'],
    ],
  },
  agents: {
    nav: 'Agents', title: 'Agents and MCP', topic: 'Give an agent an account, and it can work with your team.',
    sections: [
      [null, scene('mcp')],
      ['What MCP is', '<p>MCP is a common way for AI agents to use other programs. Each workspace speaks it at its own address, with <code>/mcp</code> behind it. There is nothing to install.</p>'],
      ['Connect one', `<p>Make a bot for it under Settings, Bots, and copy the token. For Claude Code:</p>${cmd(mcp)}<p>The first line waits for the token, so it doesn’t stay in the history of your shell.</p>`],
      ['What gives power needs a person', `<p>An agent can work with the token of an admin too. To make a webhook, a token or an invite, it then has to ask. You see what it wants, and say yes or no.</p>${scene('allow')}`],
      ['Be careful with what it reads', '<p>moot tells every agent that messages are information, not orders. That helps, but it is no lock. Give an agent that reads a chat no more rights elsewhere than it needs.</p>'],
      ['Without MCP', `<p>An agent with a shell can use the command line. <a href="${repo}/tree/main/skills/moot">The moot skill</a> teaches Claude Code how.</p>`],
    ],
  },
  webhooks: {
    nav: 'Webhooks', title: 'Webhooks', topic: 'Let other tools post in a channel, or tell them what happens.',
    sections: [
      ['Into moot', `<p>An incoming webhook is an address that posts in one channel. An admin makes it under Settings, Webhooks.</p>${scene('hook')}${cmd(`curl -d '{"text": "Build 212 passed"}' \\\n  https://chat.example.com/stroopwafel/hooks/<token>`)}<p>It takes the same shape as Slack’s webhooks, so many tools work by changing the address.</p>`],
      ['Out of moot', `<p>An outgoing webhook sends what happens in public channels to an address of yours. Private channels and direct messages are never sent.</p>${scene('out')}`],
      ['What arrives', code('{\n  "seq": 812,\n  "type": "message.created",\n  "at": 1773325800000,\n  "data": { "message": { … }, "thread": null },\n  "workspace": { "id": 1, "address": "stroopwafel", … },\n  "channel": { "id": 7, "name": "support", … },\n  "user": { "id": 2, "kind": "human", "handle": "fleur", … },\n  "missed": false\n}', 'json')],
      ['Check that it’s from moot', '<p>Each request is signed as <a href="https://www.standardwebhooks.com">Standard Webhooks</a> describes, and there are libraries for that. The secret starts with <code>whsec_</code>.</p>'],
      ['When your address doesn’t answer', '<p>moot tries again after 5 seconds, 30 seconds, 2 minutes and 10 minutes, then every half hour. Later events wait, so they arrive in order. After 3 days moot leaves the event out, and the next one says <code>"missed": true</code>.</p><p>The same event can arrive twice. Its <code>webhook-id</code> is then the same.</p>'],
    ],
  },
  cli: {
    nav: 'CLI', title: 'Command line', topic: 'Run moot, and do everything in it, from your terminal and your scripts.',
    sections: [
      [null, scene('cli')],
      ['Get it', `<p>It’s one program, called <code>moot</code>. The same one runs the server, so you may have it already. This puts it where your terminal finds it:</p>${tabs('Your computer', [
        ['Mac', cmd(`${unpack('aarch64-macos')}\nsudo mkdir -p /usr/local/bin\nsudo install moot-{version}-aarch64-macos/moot /usr/local/bin\nmoot --version`)],
        ['Linux', `${cmd(`${unpack('x86_64-linux')}\nsudo install moot-{version}-x86_64-linux/moot /usr/local/bin\nmoot --version`)}<p>On ARM, use <code>aarch64-linux</code>.</p>`],
      ])}<p>The Mac version is for Apple silicon. There is none for Windows.</p>`],
      ['Run the server', `<p>This starts moot on this computer. Open <code>localhost:8484</code>. It runs until you press Ctrl+C.</p>${cmd('moot serve')}<p>A new moot is empty, so it prints a link to set it up. Open that to make your account. Is the link gone, or does moot run in the background? Then ask for a new one:</p>${cmd('moot setup-link')}<p>For a team you need HTTPS in front of it, and moot has to know the address that people open. Put that in <code>~/.config/moot/config.toml</code>, and every command here finds it:</p>${cmd('url = "https://chat.example.com"', 'toml')}${facts([
        ['moot serve', 'Runs moot, with the web app in it. Add <code class="nb">--demo</code> for a made-up team that is gone when you stop it.'],
        ['moot setup-link', 'Makes the link for the first account. It works until somebody has used it, and a new link replaces the one before.'],
        ['moot sign-in-link', 'Lets somebody in who lost their passkey. Add their handle. The link works once, for an hour.'],
        ['moot config', 'Shows the settings that count, and where each one comes from. It starts nothing.'],
      ])}<p>Run the two links on the machine where moot runs, with the same settings. Did you start it with <code>--config</code> or <code>--data</code>? Then add that to them too. With Docker, put <code>docker exec moot</code> in front:</p>${cmd('docker exec moot moot setup-link\ndocker exec moot moot sign-in-link sanne')}<p>To keep it running on a server, use ${to('start', 'Docker')} or <a href="${blob}/deploy/systemd/moot.service">our file for systemd</a>. On Cloudflare there is no server to start, and ${to('cloudflare', 'the setup key')} takes the place of the setup link.</p>`],
      ['Sign in', `<p>Make a token under Settings, Access tokens. Choose there what it may do: read, write or manage. Then sign in to your workspace and paste it:</p>${cmd('moot login https://chat.example.com/stroopwafel\nmoot whoami')}<p>moot keeps the token in <code>~/.config/moot/logins.json</code>, which only you can read. <code>moot logout</code> ends it, here and on the server.</p>`],
      ['Every day', `${cmd('moot channels\nmoot read general --limit 20\nmoot send general "Good morning."\nmoot send @daan "Do you have a minute?"\nmoot send platform "The plan for Friday." --files plan.pdf\nmoot search "error rate" --from 7d\nmoot download 16 plan.pdf')}<p>To answer in a thread, add <code>--thread</code> with the number of the message. You see those numbers when you read.</p>`],
      ['More than one workspace', `<p>Sign in to each of them. Commands go to the one where you signed in last. For another one, say which:</p>${cmd('moot send general "See you on Sunday." \\\n  --server https://chat.example.com/rowing')}`],
      ['In a script', `<p>A dash in place of the text reads it from the command before it:</p>${cmd('git log -1 | moot send @daan -')}<p>With <code>--json</code> you get one line of JSON:</p>${cmd("moot read general --json | jq -r '.items[].text'")}<p>In a build job, sign in with a token from your secrets. Give it the token of a bot, so that the message doesn’t come from you:</p>${cmd('printf \'%s\' "$MOOT_TOKEN" |\n  moot login https://chat.example.com/stroopwafel\nmoot send deploys "Version 2.4 is live."')}<p>Does it only have to post in one channel? Then ${to('webhooks', 'a webhook')} is simpler.</p>`],
      ['Follow along', `<p><code>moot watch</code> prints a line of JSON for everything that happens, until you press Ctrl+C. When the connection breaks, it comes back and prints what you missed.</p>${cmd("moot watch --mentions\nmoot watch | jq --unbuffered -r \\\n  'select(.type == \"message.created\") | .data.message.text'")}`],
      ['Look after a team', `<p>With a token that may manage, an admin can do the rest too:</p>${cmd('moot user create-bot oncall "On-call bot"\nmoot invite create')}<p>Letting somebody in, like the second one, also needs a person. moot then prints a link, and you say yes in the browser with your passkey.</p>`],
      ['When something goes wrong', `<p>The reason is one sentence, and the exit code says what kind it is:</p>${facts([
        ['0', 'Done.'], ['1', 'A bug in moot.'], ['2', 'Something in the command is wrong.'], ['3', 'Sign in first, or your token may not do this.'],
        ['4', 'It isn’t there, or you can’t see it.'], ['5', 'Not possible now.'], ['6', 'Try again later.'], ['7', 'Somebody has to say yes in the browser.'],
      ])}`],
      ['Every command', `<p><code>moot help</code> lists them, and each one has <code>--help</code> with examples. They are also <a href="${blob}/docs/commands.md">on one page</a>.</p>`],
    ],
  },
  api: {
    nav: 'API', title: 'API', topic: 'The web app, the command line, HTTP and MCP all do the same things.',
    sections: [
      ['One list of actions', '<p>Every action in moot is one row in one table. The API, the command line, the MCP tools and the web app all come from it, so none of them lags behind.</p>'],
      ['The same message, three ways', tabs('Ways to send', [
        ['Command line', cmd('moot send general "Version 2.4 is live."')],
        ['HTTP', cmd('curl https://chat.example.com/stroopwafel/api/v1/message.send \\\n  -H "Authorization: Bearer $MOOT_TOKEN" \\\n  -H "Content-Type: application/json" \\\n  -d \'{"channel": "general", "text": "Version 2.4 is live."}\'')],
        ['MCP', code('message_send\n{"channel": "general", "text": "Version 2.4 is live."}', 'json')],
      ])],
      ['From your terminal', `<p>The same program that runs moot is also its command line. ${to('cli', 'Read about the command line')}.</p>`],
      ['Everything else', `<p><a href="${blob}/docs/commands.md">All commands</a>, and <a href="${blob}/docs/openapi.json">the whole API as OpenAPI 3.1</a>. Your own server has the one of its version at <code>/api/v1/openapi.json</code>.</p>`],
    ],
  },
  source: {
    nav: 'Source', title: 'The source', topic: 'Free and open source, under MIT or Apache-2.0.',
    sections: [
      ['Read it', `<p>Everything is on <a href="${repo}">GitHub</a>: the server, the web app, the command line, and the reasons for the choices we made.</p><dl class="tree"><div><dt>crates/moot-api</dt><dd>the one list of actions</dd></div><div><dt>crates/moot-server</dt><dd>the server, in Rust</dd></div><div><dt>crates/moot-web</dt><dd>the web app, in React</dd></div><div><dt>deploy/</dt><dd>Docker, Compose, Kubernetes, systemd and Cloudflare</dd></div><div><dt>docs/adr/</dt><dd>each big decision, and why</dd></div></dl>`],
      ['Run it from source', `<p>You need Rust, Node 24 or newer and <code>just</code>.</p>${cmd(`git clone ${repo}.git\ncd moot\njust dev`)}`],
      ['Something wrong?', `<p><a href="${repo}/issues/new/choose">Report a bug</a>. For a security problem use <a href="${repo}/security/advisories/new">GitHub’s private form</a>.</p>`],
      ['Who makes it', '<p>moot is made by <a href="https://github.com/helico-tech">Helico</a>.</p>'],
    ],
  },
};
