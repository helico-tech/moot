// Makes the product site in site/dist: one HTML file for each page, and what is in static/. No packages. `just site-preview` shows it.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { pages as product } from './src/content.js';
import { apiReference } from './src/api.js';
import { escape } from './src/reference.js';
import { home, inner, missing } from './src/front.js';

const read = file => readFileSync(new URL(`../docs/${file}.json`, import.meta.url), 'utf8');
const openapi = read('openapi'), doc = JSON.parse(openapi), baseline = JSON.parse(read('openapi-released'));
const git = args => execFileSync('git', args, { cwd: new URL('../', import.meta.url), encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
const fromTag = tag => JSON.parse(git(['show', `${tag}:docs/openapi.json`]));
const order = (a, b) => a.localeCompare(b, 'en', { numeric: true });
// The contract baseline moves at each release. For badges, keep the first published reference's baseline.
const first = '0.11.0';
let tags = [];
try { tags = git(['tag', '--list', '--sort=version:refname']).trim().split('\n'); } catch { /* a source archive has no tags */ }
const later = tags.filter(tag => /^v\d+\.\d+\.\d+$/.test(tag) && order(tag.slice(1), first) > 0 && order(tag.slice(1), doc.info.version) <= 0);
const history = [baseline.info.version === first || !tags.includes(`v${first}`) ? baseline : fromTag(`v${first}`), ...later.map(fromTag), doc];
const api = apiReference(doc, JSON.parse(read('api-examples')), history);
const pages = { ...product, ...api.pages };

const at = 'https://moot.helico.app', dist = new URL('./dist/', import.meta.url);
const html = (path, title, about, body) => {
  title = escape(title); about = escape(about);
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<meta name="description" content="${about}">
<meta name="color-scheme" content="light dark">
${path === null ? '<meta name="robots" content="noindex">' : `<link rel="canonical" href="${at}/${path}">
<meta property="og:type" content="website">
<meta property="og:url" content="${at}/${path}">
<meta property="og:title" content="${title}">
<meta property="og:description" content="${about}">
<meta property="og:image" content="${at}/og.png">
<meta name="twitter:card" content="summary_large_image">`}
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="preload" href="/fonts/inter.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/tokens.css">
<link rel="stylesheet" href="/site.css">
<noscript><link rel="stylesheet" href="/nojs.css"></noscript>
<script type="module" src="/site.js"></script>
</head>
<body>
${body}
</body>
</html>
`;
};

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist);
cpSync(new URL('./static/', import.meta.url), dist, { recursive: true });
mkdirSync(new URL('api/', dist));
const write = (name, text) => writeFileSync(new URL(name, dist), text);
const built = new Map([['', html('', 'moot · Team chat you run yourself', 'Free and open-source team chat for teams that build things. Run it on your laptop, your server or in your Cloudflare account.', home())]]);
for (const [name, page] of Object.entries(pages)) {
  built.set(name, html(name, `${page.title} · moot`, page.topic, inner(name, page)));
  if (page.markdown) write(`${name}.md`, page.markdown.replace(/\]\(\/([\w./-]+)(#[\w.-]+)?\)/g,
    (link, target, hash) => pages[target]?.markdown ? `](/${target}.md${hash ?? ''})` : link));
}
write('api/openapi.json', openapi);
write('api/search.js', `export default ${JSON.stringify(api.index)};\n`);
write('llms.txt', [
  '# moot', '', `> API and guides for moot ${doc.info.version}, team chat you run yourself.`, '',
  '## Start here', '', ...['start', 'cli', 'api', 'api/sign-in', 'api/stream', 'api/files', 'bots', 'webhooks'].map(link), '',
  '## Reference', '', ...Object.keys(api.pages).filter(name => /^api\/(?:[^/]+\.[^/]+|events|errors|types)$/.test(name)).map(link),
  `- [OpenAPI document](${at}/api/openapi.json)`, '',
].join('\n'));
function link(name) {
  const { title, topic, markdown } = pages[name];
  return `- [${title}](${at}/${name}${markdown ? '.md' : ''}): ${topic}`;
}
for (const [name, body] of built) {
  for (const [, path, anchor] of body.matchAll(/href="(\/[^"#?]*)?(#[^"]*)?"/g)) {
    if (!path && !anchor) continue;
    const target = path === undefined ? name : path.slice(1);
    if (built.has(target) ? anchor && !built.get(target).includes(`id="${anchor.slice(1)}"`) : !existsSync(new URL(target, dist))) {
      throw new Error(`/${name} links to missing ${path ?? ''}${anchor ?? ''}`);
    }
  }
  write(name ? `${name}.html` : 'index.html', body);
}
write('404.html', html(null, 'This page doesn’t exist · moot', 'This page doesn’t exist.', missing()));
write('sitemap.xml', `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${['', ...Object.keys(pages)].map(p => `<url><loc>${at}/${p}</loc></url>`).join('\n')}\n</urlset>\n`);
write('robots.txt', `User-agent: *\nAllow: /\nSitemap: ${at}/sitemap.xml\n`);
console.log(`${Object.keys(pages).length + 2} pages in site/dist`);
