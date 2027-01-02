// The front page, and the page around each of the others.
import { instance, pages, not, quickstart, repo, shot, stores, tabs, to } from './content.js';
import { message, scene, scenes } from './scenes.js';
import { monthly } from './costs.js';
import { highlight } from './highlight.js';
import { escape } from './reference.js';

const menu = page => `<header class="bar"><a class="brand" href="/"><img src="/favicon.svg" alt="" width="28" height="28">moot</a><nav aria-label="Pages">${['start', 'cloudflare', 'storage', 'workspaces', 'app', 'bots', 'agents', 'webhooks', 'cli', 'api'].map(k => `<a href="/${k}"${k === page ? ' aria-current="page"' : k === 'api' && page.startsWith('api/') ? ' aria-current="location"' : ''}>${k === 'api' ? 'API' : pages[k].nav}</a>`).join('')}<a href="${repo}">GitHub</a></nav></header>`;
const footer = `<footer><span>Free and open source, MIT or Apache-2.0</span>${to('why', 'Why moot')}${to('source', 'Source')}<a href="${repo}">GitHub</a><a href="https://github.com/helico-tech">Made by Helico</a></footer>`;
const button = (page, text, look = '') => `<a class="btn ${look}" href="/${page}">${text}</a>`;
const places = [
  ['On your computer', 'To look around, or for yourself.', 'Docker, or the program for your Mac or Linux.', 'On your own disk.', 'start', 'Start on your computer'],
  ['On your server', 'For a team, on a machine you look after.', 'A Linux server with Docker, and a name that points to it.', 'On your server, in SQLite or in your own Postgres.', 'start', 'Start on your server'],
  ['On Cloudflare', 'For a team, without a server.', 'A Cloudflare account on the $5 plan, and GitHub or GitLab.', 'In your own Cloudflare account. We can’t see it.', 'cloudflare', 'Start on Cloudflare'],
];
const ways = [['In the browser', 'Type it and press Enter. On a phone too.'], ['In a terminal', null, 'moot send deploys "Version 2.4 is live."'], ['From a program', null, 'POST /stroopwafel/api/v1/message.send\n{"channel": "deploys", "text": "Version 2.4 is live."}'], ['From an agent', null, 'message_send\n{"channel": "deploys", "text": "Version 2.4 is live."}']];

export const home = () => `<div class="blue">${menu('home')}<div class="hero"><h1>Team chat you run yourself.</h1>
    <div><p>Free and open source, for teams that build things. Run it on your laptop, your server or in your Cloudflare account.</p><p>${button('start', 'Get started', 'white')}<a class="btn ghost" href="#try">Try the demo</a></p></div></div></div>
  <div class="overlap">${shot('chat', 'A team talks in #general about the release of version 2.4. Beside it is a thread about a new dashboard', 1440, 900, true)}<p class="small">Stroopwafel Software is a made-up company. They make an app for invoices.</p></div>
  <main class="front">
    <section class="live"><div class="intro"><h2>Your scripts and agents are in the room</h2><p>A bot has a name and a place in the channel, like everybody else. This is what that looks like.</p></div>
      ${tabs('Examples', ['bot', 'hook', 'mcp', 'out', 'allow'].map(k => [scenes[k].tab, scene(k)]))}
      <p class="more">${to('bots', 'Make a bot')}${to('agents', 'Connect an agent with MCP')}${to('webhooks', 'Use webhooks')}</p></section>
    <section class="know"><div><h2>You know how it works</h2><p>Channels, threads, direct messages, reactions, mentions, files and search. They are where you expect them.</p><p>There are no passwords. You sign in with a passkey, such as your fingerprint.</p><p>Install it on your phone and your computer, straight from your own address. It gets an icon of its own, and tells you when somebody needs you.</p><p class="more">${to('app', 'See how to install it')}</p></div>${shot('phone', 'The same conversation in #general on a phone', 390, 844)}</section>
    <section class="many"><div class="intro"><h2>One moot, several teams</h2><p>You run moot once. In it you make a workspace for each team, with its own people, channels and files. Everybody signs in once and switches between theirs.</p></div>${instance}<p class="more">${to('workspaces', 'How workspaces work')}</p></section>
    <section id="try" class="start"><h2>Try it now</h2>${quickstart()}</section>
    <section><h2>Then pick a place for your own</h2><div class="places">${places.map(([name, line, need, data, page, text]) => `<article><h3>${name}</h3><p class="line">${line}</p><dl><dt>You need</dt><dd>${need}</dd><dt>Your data</dt><dd>${data}</dd></dl>${button(page, text)}</article>`).join('')}</div></section>
    <section class="many"><div class="intro"><h2>You choose where the data goes</h2><p>On your own server it works without any settings. Do you already have Postgres, or a bucket for files? Name them in a small file.</p></div>${stores}<p class="more">${to('storage', 'The settings for each of them')}</p></section>
    <section class="costs"><div><h2>Twenty people on Cloudflare, about $6 a month</h2><p>moot is free. You pay Cloudflare, for the whole team and not for each person. This is our estimate.</p><p>${to('cloudflare', 'See how we worked that out')}</p></div>${monthly}</section>
    <section class="four"><div class="intro"><h2>One message, four ways to send it</h2><p>Everything you can do in the web app, a script or an agent can do too, with the rights you give it.</p></div>
      <div class="ways">${ways.map(([name, text, c]) => `<div><b>${name}</b>${c ? `<pre><code>${highlight(c, name === 'In a terminal' ? 'sh' : 'json')}</code></pre>` : `<p>${text}</p>`}</div>`).join('')}<div class="result"><b>In #deploys</b>${message('bram', 'Version 2.4 is live.')}</div></div><p class="more">${to('cli', 'The command line')}${to('api', 'The API')}</p></section>
    <section class="leaves"><h2>Small on purpose</h2><p>moot leaves things out, so that what is there stays good.</p><dl class="not">${not.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl><p class="more">${to('why', 'Why we make moot')}</p></section>
    <section class="source"><h2>Read every line of it</h2><p>The server is Rust, the web app is React, and the reasons behind both are in the repository. MIT or Apache-2.0, as you choose.</p><p><a class="btn white" href="${repo}">See it on GitHub</a>${button('source', 'Run it from source', 'ghost')}</p></section>
  </main>${footer}`;

const id = h => h.toLowerCase().replace(/[^a-z]+/g, '-').replace(/^-|-$/g, '');
export const inner = (page, p) => {
  const anchor = (h, custom) => custom ?? id(h);
  return `${menu(page)}<main class="doc"><div class="dochead"><h1>${escape(p.title)}</h1><p>${escape(p.topic)}</p>${p.context ? `<div class="doc-context">${p.context}</div>` : ''}</div>
    <nav class="toc" aria-label="On this page">${p.sections.filter(([h]) => h).map(([h, , custom]) => `<a href="#${anchor(h, custom)}">${h}</a>`).join('')}</nav>
    <div class="body">${p.sections.map(([h, html, custom]) => h ? `<section id="${anchor(h, custom)}"><h2>${h}</h2>${html}</section>` : `<section>${html}</section>`).join('')}</div></main>${footer}`;
};
export const missing = () => `${menu('')}<main class="doc"><div class="dochead"><h1>This page doesn’t exist</h1><p><a href="/">Go to the front page</a></p></div></main>${footer}`;
