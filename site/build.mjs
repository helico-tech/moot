// Makes the product site in site/dist: one HTML file for each page, and what is in static/. No packages. `just site-preview` shows it.
import { cpSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { pages } from './src/content.js';
import { home, inner, missing } from './src/front.js';

const at = 'https://moot.helico.app', dist = new URL('./dist/', import.meta.url);
const html = (path, title, about, body) => `<!doctype html>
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

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist);
cpSync(new URL('./static/', import.meta.url), dist, { recursive: true });
const write = (name, text) => writeFileSync(new URL(name, dist), text);
write('index.html', html('', 'moot · Team chat you run yourself', 'Free and open-source team chat for teams that build things. Run it on your laptop, your server or in your Cloudflare account.', home()));
for (const [name, page] of Object.entries(pages)) write(`${name}.html`, html(name, `${page.title} · moot`, page.topic, inner(name)));
write('404.html', html(null, 'This page doesn’t exist · moot', 'This page doesn’t exist.', missing()));
write('sitemap.xml', `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${['', ...Object.keys(pages)].map(p => `<url><loc>${at}/${p}</loc></url>`).join('\n')}\n</urlset>\n`);
write('robots.txt', `User-agent: *\nAllow: /\nSitemap: ${at}/sitemap.xml\n`);
console.log(`${Object.keys(pages).length + 2} pages in site/dist`);
