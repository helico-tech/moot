// The words of the site. Commands come from README.md, deploy/ and the 0.11.0 release.
import { readFileSync } from 'node:fs';
import { scene } from './scenes.js';
import { monthly, free, table } from './costs.js';

export const repo = 'https://github.com/helico-tech/moot';
const blob = `${repo}/blob/main`, down = `${repo}/releases/download/v0.11.0/moot-0.11.0`;
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/--[a-z-]+/g, '<span class="nb">$&</span>');
const cmd = text => `<div class="cmd"><pre><code>${esc(text)}</code></pre><button data-copy class="js">Copy</button></div>`;
const code = text => `<div class="cmd plain"><pre><code>${esc(text)}</code></pre></div>`;
export const to = (page, text) => `<a href="/${page}">${text}</a>`;
export const shot = (file, alt, w, h, first) => `<picture><source media="(prefers-color-scheme: dark)" srcset="/img/${file}-dark.png"><img class="shot ${file}" src="/img/${file}-light.png" alt="${alt}" width="${w}" height="${h}"${first ? ' fetchpriority="high"' : ' loading="lazy"'}></picture>`;
export const tabs = (name, list) => `<div class="tabs" data-tabs><div class="tablist js" role="group" aria-label="${name}">${list.map(([t], i) => `<button data-tab="${i}" aria-pressed="${!i}">${t}</button>`).join('')}</div>${list.map(([, html], i) => `<div data-panel="${i}"${i ? ' hidden' : ''}><p class="nojs"><b>${list[i][0]}</b></p>${html}</div>`).join('')}</div>`;
const facts = list => `<dl class="facts">${list.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>`;
const unpack = os => `curl -fL ${down}-${os}.tar.gz | tar -xz`;

const quick = [
  ['Docker', 'docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo', 'A made-up team to look around in. Then open localhost:8484. Ctrl+C stops it, and nothing is kept.'],
  ['Mac', `${unpack('aarch64-macos')} &&\n  ./moot-0.11.0-aarch64-macos/moot serve --demo`, 'The same demo without Docker, on a Mac with Apple silicon. Then open localhost:8484.'],
  ['Linux', `${unpack('x86_64-linux')} &&\n  ./moot-0.11.0-x86_64-linux/moot serve --demo`, 'The same demo without Docker. On ARM, use aarch64-linux. Then open localhost:8484.'],
  ['Cloudflare', null, 'Your own moot, without a server. It takes about ten minutes, and needs Cloudflare’s $5 plan.'],
];
export const quickstart = () => tabs('Ways to start', quick.map(([name, command, hint]) => [name, command ? `${cmd(command)}<p>${hint}</p>` : `<p>${hint}</p><p><a class="btn" href="/cloudflare">See the steps for Cloudflare</a></p>`]));
const mcp = 'read -rs MOOT_TOKEN\nclaude mcp add --transport http moot \\\n  https://chat.example.com/stroopwafel/mcp \\\n  --header "Authorization: Bearer $MOOT_TOKEN"';
export const not = [
  ['Calls and screen sharing', 'Paste a link to a call.'], ['Passwords', 'You sign in with a passkey.'],
  ['End-to-end encryption', 'The server can read what is on it, so run one you trust.'], ['Apps from a store', 'Install the web app from your browser.'],
  ['Channels shared between teams', 'One server holds many workspaces, with one sign-in.'], ['Plugins', 'Bots, webhooks and an API.'],
];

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
        ['Mac', `${cmd(`${unpack('aarch64-macos')}\n./moot-0.11.0-aarch64-macos/moot serve`)}<p>In a second terminal, in the same folder:</p>${cmd('./moot-0.11.0-aarch64-macos/moot setup-link')}`],
        ['Linux', `${cmd(`${unpack('x86_64-linux')}\n./moot-0.11.0-x86_64-linux/moot serve`)}<p>In a second terminal, in the same folder:</p>${cmd('./moot-0.11.0-x86_64-linux/moot setup-link')}`],
        ['A server', `<p>You need a Linux server with Docker, and a name that points to it. Copy <a href="${blob}/deploy/compose/docker-compose.yml">docker-compose.yml</a> to an empty folder there. In that folder:</p>${cmd('echo MOOT_HOST=chat.example.com > .env\ndocker compose up --wait --wait-timeout 60 &&\n  docker compose exec moot moot setup-link')}<p>Caddy comes with it, and gets the HTTPS certificate.</p>`],
        ['Cloudflare', `<p>No server and no terminal. ${to('cloudflare', 'Follow the steps for Cloudflare')}.</p>`],
      ])}`],
      ['2. Make your account', `<div class="beside"><div><p>Open the setup link. Name your workspace, fill in your name and press <b>Make a passkey</b>.</p><p>You are now the owner. The link doesn’t work a second time.</p><p>A passkey belongs to one address. One made at localhost doesn’t work at chat.example.com, so choose the final address before you invite a team.</p></div>${shot('setup', 'The page “Set up moot”, with fields for the workspace, its address, your name and your handle, and the button “Make a passkey”', 520, 680)}</div>`],
      ['3. Bring your team', '<p>Press <b>Invite people</b> in the sidebar and send the link. Each person makes their own passkey. Then add a passkey on a second device of yours, so that losing one doesn’t lock you out.</p>'],
      ['Which place fits?', facts([
        ['Your computer', 'To try it, or for yourself. Only this computer can open it.'],
        ['Your server', 'For a team, on a machine you look after. Records go in SQLite or Postgres, files in a folder, AWS S3 or Azure. You make the backups.'],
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
  bots: {
    nav: 'Bots', title: 'Bots', topic: 'A program with a name and a place in the channel.',
    sections: [
      [null, scene('bot')],
      ['Make one', '<p>An admin makes the bot under Settings, Bots, and copies its token. Then add the bot to a channel, or let it join a public one itself.</p>'],
      ['The whole bot', `<p>It follows the events of your workspace over a WebSocket, and answers with a <code>POST</code>. This runs on Node 22 or newer, without a package. Any language that can do both works.</p>${cmd(readFileSync(new URL('./bot.mjs', import.meta.url), 'utf8').trim())}`],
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
      ['What arrives', code('{\n  "seq": 812,\n  "type": "message.created",\n  "at": 1773325800000,\n  "data": { "message": { … }, "thread": null },\n  "workspace": { "id": 1, "address": "stroopwafel", … },\n  "channel": { "id": 7, "name": "support", … },\n  "user": { "id": 2, "kind": "human", "handle": "daan", … },\n  "missed": false\n}')],
      ['Check that it’s from moot', '<p>Each request is signed as <a href="https://www.standardwebhooks.com">Standard Webhooks</a> describes, and there are libraries for that. The secret starts with <code>whsec_</code>.</p>'],
      ['When your address doesn’t answer', '<p>moot tries again after 5 seconds, 30 seconds, 2 minutes and 10 minutes, then every half hour. Later events wait, so they arrive in order. After 3 days moot leaves the event out, and the next one says <code>"missed": true</code>.</p><p>The same event can arrive twice. Its <code>webhook-id</code> is then the same.</p>'],
    ],
  },
  api: {
    nav: 'API', title: 'API and command line', topic: 'The web app, the command line, HTTP and MCP all do the same things.',
    sections: [
      ['One list of actions', '<p>Every action in moot is one row in one table. The API, the command line, the MCP tools and the web app all come from it, so none of them lags behind.</p>'],
      ['The same message, three ways', tabs('Ways to send', [
        ['Command line', cmd('moot send general "Sluis 2.4 is live."')],
        ['HTTP', cmd('curl https://chat.example.com/stroopwafel/api/v1/message.send \\\n  -H "Authorization: Bearer $MOOT_TOKEN" \\\n  -H "Content-Type: application/json" \\\n  -d \'{"channel": "general", "text": "Sluis 2.4 is live."}\'')],
        ['MCP', code('message_send\n{"channel": "general", "text": "Sluis 2.4 is live."}')],
      ])],
      ['From your terminal', `<p>The program that runs the server is also the command line. Make a token under Settings, Access tokens.</p>${cmd('moot login https://chat.example.com/stroopwafel\nmoot read general --limit 20\nmoot search flaky test\ngit log -1 | moot send @daan -')}`],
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
