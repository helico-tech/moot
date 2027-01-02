// `just site`: serves site/dist as Cloudflare does and opens every page. With an address it looks at that site: node scripts/site.mjs https://moot.helico.app
import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
const { chromium } = createRequire(new URL('../crates/moot-web/ui/package.json', import.meta.url))('@playwright/test');

const given = process.argv[2]?.replace(/\/$/, ''), at = given ?? 'http://localhost:8788', shots = 'target/shots/site';
const pages = readdirSync('site/dist').filter(f => f.endsWith('.html') && f !== '404.html').map(f => f.replace(/(index)?\.html$/, '')).concat('not-there');
mkdirSync(shots, { recursive: true });
const answers = url => fetch(url).then(r => r.status, e => e.message);
if (!given && typeof await answers(at) === 'number') throw new Error('Port 8788 is in use, so this would look at another site. Stop that one first.');
const server = given ? undefined : spawn('npx', ['--yes', 'wrangler@4', 'dev', '--config', 'site/wrangler.jsonc', '--port', '8788'], { stdio: 'ignore', detached: true });
let bad = 0;
const say = (...what) => { bad++; console.log('site:', ...what); };
try {
  for (let i = 0; await answers(at) !== 200; i++) {
    if (i > 60) throw new Error(`no answer from ${at}`);
    await new Promise(r => setTimeout(r, 1000));
  }
  const browser = await chromium.launch(), inside = new Set(), outside = new Set();
  for (const javaScriptEnabled of [true, false]) for (const colorScheme of ['light', 'dark']) for (const [size, width, height] of [['desktop', 1440, 900], ['phone', 390, 844]]) {
    const context = await browser.newContext({ viewport: { width, height }, colorScheme, reducedMotion: 'reduce', javaScriptEnabled });
    for (const name of pages) {
      const page = await context.newPage(), lost = name === 'not-there', which = `${name || 'front'}--${size}--${colorScheme}${javaScriptEnabled ? '' : '--no-script'}`;
      page.on('pageerror', e => say(which, e.message));
      page.on('console', m => { if (m.type() === 'error' && !lost) say(which, m.text()); });
      page.on('request', r => { if (!r.url().startsWith(at)) say(which, 'asks another host:', r.url()); });
      page.on('response', r => { if (r.status() >= 400 && !lost) say(which, r.status(), r.url()); });
      const answer = await page.goto(`${at}/${name}`, { waitUntil: 'networkidle' });
      if (answer.status() !== (lost ? 404 : 200)) say(which, 'answers', answer.status());
      const found = await page.evaluate(() => ({
        wide: document.documentElement.scrollWidth - innerWidth,
        // A rule for one example that also catches another can lift a part of it out of its frame, over the page.
        loose: [...document.querySelectorAll('.scene, .film')].flatMap(figure => {
          const f = figure.getBoundingClientRect();
          return [...figure.querySelectorAll('*')].filter(part => {
            const p = part.getBoundingClientRect();
            return p.width && p.height && (p.top < f.top - 1 || p.left < f.left - 1 || p.bottom > f.bottom + 1 || p.right > f.right + 1);
          }).map(part => part.className || part.tagName);
        }),
        dead: [...document.querySelectorAll('a[href^="#"]')].filter(a => !document.getElementById(a.hash.slice(1))).map(a => a.hash),
        links: [...document.querySelectorAll('a')].map(a => a.href.split('#')[0]),
      }));
      if (found.wide > 0) say(which, `is ${found.wide} px wider than the screen`);
      if (found.loose.length) say(which, 'has parts outside their frame:', ...new Set(found.loose));
      if (found.dead.length) say(which, 'leads nowhere:', ...found.dead);
      for (const link of found.links) (link.startsWith(at) ? inside : outside).add(link);
      await page.screenshot({ path: `${shots}/${which}.png`, fullPage: true });
      await page.close();
    }
    await context.close();
  }
  await browser.close();
  for (const link of inside) if (await answers(link) !== 200) say('dead link', link);
  // The button of Cloudflare leads to a page that refuses programs: 403.
  for (const link of outside) { const status = await answers(link); if (status !== 200 && !(status === 403 && link.includes('cloudflare.com'))) say('dead link', link, status); }
} finally {
  if (server) process.kill(-server.pid);
}
console.log(bad ? `site: ${bad} things are wrong` : `site: ${pages.length} pages are good. Look at them in ${shots}/`);
process.exitCode = bad ? 1 : 0;
