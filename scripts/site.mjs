// `just site`: serves site/dist as Cloudflare does and opens every page. With an address it looks at that site: node scripts/site.mjs https://moot.helico.app
import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
const { chromium, expect } = createRequire(new URL('../crates/moot-web/ui/package.json', import.meta.url))('@playwright/test');

const port = process.env.SITE_PORT ?? '8788';
const given = process.argv[2]?.replace(/\/$/, ''), at = given ?? `http://localhost:${port}`, shots = 'target/shots/site';
const pages = readdirSync('site/dist', { recursive: true }).filter(f => f.endsWith('.html') && f !== '404.html').map(f => f === 'index.html' ? '' : f.slice(0, -5)).concat('not-there');
mkdirSync(shots, { recursive: true });
const answers = url => fetch(url).then(r => r.status, e => e.message);
if (!given && typeof await answers(at) === 'number') throw new Error(`Port ${port} is in use, so this would look at another site. Stop that one first.`);
const server = given ? undefined : spawn('npx', ['--yes', 'wrangler@4.177.0', 'dev', '--config', 'site/wrangler.jsonc', '--port', port], { stdio: ['ignore', 'pipe', 'inherit'], detached: true });
let bad = 0;
const say = (...what) => { bad++; console.log('site:', ...what); };
try {
  if (server) {
    const lines = createInterface({ input: server.stdout });
    let ready = false;
    for await (const line of lines) if (line.includes(`Ready on ${at}`)) { ready = true; break; }
    server.stdout.resume();
    if (!ready) throw new Error(`Wrangler did not start at ${at}`);
  }
  const browser = await chromium.launch(), inside = new Set(), outside = new Set();
  for (const javaScriptEnabled of [true, false]) for (const colorScheme of ['light', 'dark']) for (const [size, width, height] of [['desktop', 1440, 900], ['phone', 390, 844]]) {
    const context = await browser.newContext({ viewport: { width, height }, colorScheme, reducedMotion: 'reduce', javaScriptEnabled });
    for (const name of pages) {
      const page = await context.newPage(), lost = name === 'not-there', which = `${name || 'front'}--${size}--${colorScheme}${javaScriptEnabled ? '' : '--no-script'}`;
      page.on('pageerror', e => say(which, e.message));
      page.on('console', m => { if (m.type() === 'error' && !lost) say(which, m.text()); });
      page.on('request', r => { if (new URL(r.url()).origin !== new URL(at).origin) say(which, 'asks another host:', r.url()); });
      page.on('response', r => {
        if (r.status() >= 400 && !lost) say(which, r.status(), r.url());
      });
      const answer = await page.goto(`${at}/${name}`);
      if (await answer.headerValue('set-cookie')) say(which, 'sets a cookie');
      if (name === 'api' && size === 'desktop' && colorScheme === 'light' && javaScriptEnabled) {
        const search = page.getByRole('searchbox', { name: 'Find an operation' });
        for (const query of ['message.send', 'send a message to a channel', 'nonce']) {
          await search.fill(query);
          await expect(page.getByRole('link', { name: 'workspace.delete', exact: true })).toBeHidden();
          await expect(page.getByRole('link', { name: 'message.send', exact: true })).toBeVisible();
          await search.fill('');
          await expect(page.getByRole('link', { name: 'workspace.delete', exact: true })).toBeVisible();
        }
      }
      if (answer.status() !== (lost ? 404 : 200)) say(which, 'answers', answer.status());
      if (name === 'api/message.send' && size === 'desktop' && colorScheme === 'light' && !javaScriptEnabled) {
        await expect(page.getByRole('heading', { name: 'message.send' })).toBeVisible();
        const example = page.getByText('Example 2', { exact: true });
        await example.click();
        await expect(example.locator('..')).toHaveAttribute('open', '');
        await example.click();
      }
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
      // Every operation uses the same layout. Keep pictures of a write and an action that asks first.
      if (!/^api\/[^/]+\.[^/]+$/.test(name) || ['api/message.send', 'api/workspace.delete'].includes(name)) {
        await page.screenshot({ path: `${shots}/${which.replaceAll('/', '--')}.png`, fullPage: true });
      }
      await page.close();
    }
    if ((await context.cookies()).length) say('browser kept cookies');
    await context.close();
  }
  await browser.close();
  for (const link of inside) if (await answers(link) !== 200) say('dead link', link);
  for (const path of ['llms.txt', 'api/openapi.json', 'api/message.send.md']) if (await answers(`${at}/${path}`) !== 200) say('missing file', path);
  // The button of Cloudflare leads to a page that refuses programs: 403.
  if (!process.env.SITE_LOCAL_ONLY) for (const link of outside) {
    const status = await answers(link);
    if (status !== 200 && !(status === 403 && link.includes('cloudflare.com'))) say('dead link', link, status);
  }
} finally {
  if (server) process.kill(-server.pid);
}
console.log(bad ? `site: ${bad} things are wrong` : `site: ${pages.length} pages are good. Pictures are in ${shots}/`);
process.exitCode = bad ? 1 : 0;
