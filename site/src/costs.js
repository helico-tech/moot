// From `just cloudflare-bench`, 2 January 2027 (local workerd, a made-up day times 30), and Cloudflare's prices and Free limits of that day.
const teams = [
  { people: 3, messages: '100', uploads: 5, above: 0, rows: 72032, objects: 26698 },
  { people: 20, messages: '1,000', uploads: 50, above: .75, rows: 442536, objects: 191268 },
  { people: 50, messages: '5,000', uploads: 250, above: 15.65, rows: 1459030, objects: 728618 },
];
const n = x => x.toLocaleString('en'), usd = x => `$${x.toFixed(2)}`, LIMIT = 100000, pct = x => `${Math.round(x / LIMIT * 100)}%`;
const bar = (label, value, width, tip) => `<div class="bar-row" tabindex="0"><span class="name">${label}</span><span class="track"><span class="fill" style="width:${width}%"></span><span class="value" style="left:${width}%">${value}</span></span><span class="tip" role="tooltip">${tip}</span></div>`;
const axis = (ticks, max) => `<div class="axis" aria-hidden="true">${ticks.map(([v, t]) => `<span style="left:${v / max * 100}%">${t}</span>`).join('')}</div>`;
const grid = (ticks, max) => ticks.map(([v]) => `<i style="left:${v / max * 100}%"></i>`).join('');

const M = 25, mt = [[0, '$0'], [5, '$5'], [10, '$10'], [15, '$15'], [20, '$20']];
export const monthly = `<figure class="chart"><figcaption><b>What Cloudflare charges for the whole team</b><span>US dollars a month, the $5 plan included</span></figcaption>
  <div class="plot"><div class="grid">${grid(mt, M)}</div>${teams.map(t => bar(`${t.people} people`, usd(5 + t.above), (5 + t.above) / M * 100, `${t.messages} messages and ${t.uploads} files a day. ${usd(5)} for the plan and ${usd(t.above)} on top. ${usd(17.5 + t.above)} if moot never sleeps.`)).join('')}${axis(mt, M)}</div></figure>`;

const F = 500, ft = [[0, '0%'], [100, '100%'], [200, '200%'], [300, '300%'], [400, '400%']];
export const free = `<figure class="chart"><figcaption><b>How much of the Free plan a team uses</b><span>Of the tightest daily limit: 100,000 rows written</span></figcaption>
  <div class="plot"><div class="grid">${grid(ft, F)}<u style="left:20%"><span>Free limit</span></u></div>${teams.slice(0, 2).map(t => bar(`${t.people} people`, pct(t.rows), t.rows / LIMIT / F * 1e4, `${n(t.rows)} rows written a day, and ${n(t.objects)} of 100,000 object requests.`)).join('')}${axis(ft, F)}</div></figure>`;

export const table = `<details class="numbers"><summary>The numbers in a table</summary><div class="scroll"><table><thead><tr><th>Team</th><th>Messages and files a day</th><th>A month</th><th>If moot never sleeps</th><th>Rows written a day, of 100,000 free</th><th>Object requests a day, of 100,000 free</th></tr></thead><tbody>${teams.map(t => `<tr><td>${t.people} people</td><td>${t.messages} and ${t.uploads}</td><td>${usd(5 + t.above)}</td><td>${usd(17.5 + t.above)}</td><td>${n(t.rows)} (${pct(t.rows)})</td><td>${n(t.objects)} (${pct(t.objects)})</td></tr>`).join('')}</tbody></table></div></details>`;
