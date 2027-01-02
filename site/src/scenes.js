// Live-like examples: what happens outside moot on the left, what the team sees on the right.
// The commands, tool names and answers are those of 0.11.0; the people and their messages are made up.
import { highlight } from './highlight.js';
import { commands, webhookExcerpt } from './guides.js';

const people = {
  sanne: ['Sanne de Vries', 'face-sanne.png'], daan: ['Daan Visser', 'face-daan.png'], priya: ['Priya Nair', 'face-priya.png'], bram: ['Bram Jansen', 'face-bram.png'],
  fleur: ['Fleur Daniëls', '#9a4570', 'FD'], lee: ['Lee', '#2c7a58', 'LE'],
  deploys: ['Deploys', '#4d5059', 'DE', true], issues: ['Issue bot', '#4d5059', 'IB', true], helper: ['Claude', '#6a4fb0', 'CL', true], oncall: ['On-call bot', '#a8522f', 'OB', true],
};
// Steps in order. cmd: typed on the left. out: appears on the left. tool: an agent's call. post: a message in moot. ask: the question in the browser.
export const scenes = {
  bot: {
    tab: 'A bot answers', title: 'Somebody asks, a bot answers', left: 'Your bot, on the HTTP API', channel: 'platform',
    steps: [
      ['tool', 'WebSocket /stroopwafel/api/v1/events', 'Connected. The bot hears what happens in its channels.'],
      ['post', 'fleur', '<mark>@oncall</mark> who can I call tonight if the site goes down?'],
      ['out', '{"seq": 812, "type": "message.created", "data": {"message": {"id": 563, "text": "@oncall who can I call tonight…'],
      ['note', 'Your code looks it up in the schedule.'],
      ['tool', 'POST /stroopwafel/api/v1/message.send', '{"channel": 2, "thread_id": 563, "text": "Priya until 08:00, then Daan."}'],
      ['reply', 'oncall', 'Priya until 08:00, then Daan.'],
      ['react', '👍', 1],
    ],
  },
  cli: {
    tab: 'In a terminal', title: 'Read and write without leaving your terminal', left: 'Your terminal', channel: 'general',
    steps: [
      ['post', 'bram', 'Version 2.4 is live. I’m watching the error rate for the next half hour.'],
      ['cmd', 'moot read general --limit 1'],
      ['out', '…  #general  @bram  Version 2.4 is live. I’m watching…'],
      ['cmd', 'git log -1 --format=%s | moot send general -'],
      ['post', 'sanne', 'Update the docs for version 2.4'],
      ['react', '👍', 2],
    ],
  },
  hook: {
    tab: 'A webhook posts', title: 'Your pipeline says what went live', left: 'The last step of your deploy', channel: 'deploys',
    steps: [
      ['note', 'Build 212: tests passed, image pushed, deployed.'],
      ['cmd', commands.postHook.split('\n').slice(1).join('\n')],
      ['post', 'deploys', webhookExcerpt.data.message.text],
      ['out', 'ok'],
      ['react', '🎉', 3],
      ['post', 'bram', 'I’m watching the error rate for the next half hour.'],
    ],
  },
  mcp: {
    tab: 'An agent helps', title: 'An agent reads, and writes a summary', left: 'Claude Code, connected with MCP', channel: 'platform',
    steps: [
      ['you', 'What did we decide about the totals on the new dashboard? Post it in #platform.'],
      ['tool', 'message_search', '{"query": "dashboard", "channel": "general"}'],
      ['tool', 'message_list', '{"channel": "general", "thread_id": 542}'],
      ['note', 'Read 14 replies.'],
      ['tool', 'message_send', '{"channel": "platform", "text": "The dashboard shows what still has to be paid…"}'],
      ['post', 'helper', 'The dashboard shows what still has to be paid, with one total for each currency. Omar’s index, pull request 482, goes in first.'],
      ['post', 'bram', 'That’s the whole thread. Thanks!'],
      ['react', '❤️', 2],
    ],
  },
  out: {
    tab: 'A webhook listens', title: 'Your own tool hears what happens', left: 'Your program, at the address you gave', channel: 'support',
    steps: [
      ['post', 'fleur', 'A customer can’t open the new PDF export.'],
      ['out', 'POST /moot\nwebhook-id: 4-812\nwebhook-signature: v1,not-a-real-signature\n{"type": "message.created", "channel": {"name": "support"}, …}'],
      ['note', 'The signature is right. Your program makes an issue.'],
      ['out', '200 OK'],
      ['tool', 'POST /stroopwafel/api/v1/message.send', '{"channel": "support", "thread_id": 571, "text": "I opened issue 318 for this."}'],
      ['reply', 'issues', 'I opened issue 318 for this.'],
    ],
  },
  allow: {
    tab: 'An agent asks first', title: 'Some things need a person', left: 'An agent, with the token of an admin', channel: null,
    steps: [
      ['you', 'Make a webhook for #deploys.'],
      ['tool', 'webhook_create', '{"kind": "incoming", "name": "Deploys", "channel": "deploys"}'],
      ['out', 'Somebody has to say yes to this in the browser. Open the link, or give it to them.'],
      ['ask', 'Create a webhook', '“Deploys”, into #deploys'],
      ['press'],
      ['tool', 'webhook_create', '{…, "question": "…"}'],
      ['note', 'The webhook is there.'],
    ],
  },
};

const coloured = s => s.replace(/\{.*/s, json => '\0' + json).split('\0').map((part, i) => i || part === '' ? highlight(part, 'json') : esc(part)).join('');
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const face = ([name, look, initials]) => look.endsWith('.png') ? `<img class="face" src="/img/${look}" width="34" height="34" alt="">` : `<span class="face" style="background:${look}" aria-hidden="true">${initials}</span>`;
export const message = (who, text, extra = '') => {
  const p = people[who];
  return `<div class="msg">${face(p)}<div><p class="who"><b>${p[0]}</b>${p[3] ? '<span class="tag">Bot</span>' : ''}</p><p>${text}</p>${extra}</div></div>`;
};
// Everything is in the page from the start, so nothing moves when it appears, and without JavaScript it is all there.
export function scene(key) {
  const s = scenes[key], left = [], right = [];
  s.steps.forEach(([kind, a, b], i) => {
    const at = `class="step ${kind}" data-i="${i}"`;
    if (kind === 'cmd') left.push(`<li ${at}><code><i>$ </i><span data-type>${highlight(a, 'sh')}</span></code></li>`);
    if (kind === 'out') left.push(`<li ${at}><code>${coloured(a)}</code></li>`);
    if (kind === 'note') left.push(`<li ${at}>${a}</li>`);
    if (kind === 'you') left.push(`<li ${at}><b>You</b><span data-type>${esc(a)}</span></li>`);
    if (kind === 'tool') left.push(`<li ${at}><b>${a}</b><code>${coloured(b)}</code></li>`);
    if (kind === 'post' || kind === 'reply') right.push(`<li ${at}>${message(a, b)}</li>`);
    if (kind === 'react') right.push(`<li ${at}><span class="reaction">${a} ${b}</span></li>`);
    if (kind === 'ask') right.push(`<li ${at}><div class="card"><img src="/favicon.svg" width="28" height="28" alt=""><b>laptop asks: ${a}</b><p>In Stroopwafel Software<br>${b}</p><p class="answers"><span>No</span><span data-allow>Allow</span></p></div></li>`);
  });
  return `<figure class="scene" data-scene="${key}"><figcaption><b>${s.title}</b><button data-play class="js">Play again</button></figcaption>
    <div class="panes"><div class="outside"><h3>${s.left}</h3><ol>${left.join('')}</ol></div>
    <div class="inside"><h3>${s.channel ? `<i>#</i> ${s.channel}` : 'In your browser'}</h3><ol>${right.join('')}</ol></div></div></figure>`;
}
