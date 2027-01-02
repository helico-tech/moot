// Two forms of the same reference blocks. Prose uses links and inline code, not raw HTML.
import { highlight } from './highlight.js';

export const escape = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
export const inline = s => String(s).split(/(`[^`\n]+`|\[[^\]\n]+\]\((?:\/[\w./#-]*|https:\/\/[^\s)]+)\))/g).map((part, i) => {
  if (i % 2 === 0) return escape(part);
  if (part.startsWith('`')) return `<code>${escape(part.slice(1, -1))}</code>`;
  const [, label, href] = part.match(/^\[(.+)\]\((.+)\)$/);
  return `<a href="${escape(href)}">${escape(label)}</a>`;
}).join('');

export const paragraph = text => ({ md: text, html: `<p>${inline(text)}</p>` });
export const code = (language, text) => ({
  md: `\`\`\`${language}\n${text}\n\`\`\``,
  html: `<div class="cmd"><pre><code>${highlight(text, language)}</code></pre><button data-copy class="js">Copy</button></div>`,
});
export const list = items => ({
  md: items.map(item => `- ${item}`).join('\n'),
  html: `<ul>${items.map(item => `<li>${inline(item)}</li>`).join('')}</ul>`,
});
export const fields = rows => ({
  md: rows.map(([name, text]) => `- ${name}: ${text}`).join('\n'),
  html: `<dl class="facts">${rows.map(([name, text]) => `<div><dt>${inline(name)}</dt><dd>${inline(text)}</dd></div>`).join('')}</dl>`,
});
export const section = (heading, ...blocks) => [heading, blocks];
export const fold = (label, blocks, id) => ({
  md: `${id ? `<a id="${id}"></a>\n` : ''}### ${label}\n\n${blocks.map(b => b.md).join('\n\n')}`,
  html: `<details class="ref-fold"${id ? ` id="${escape(id)}"` : ''}><summary>${inline(label)}</summary>${blocks.map(b => b.html).join('')}</details>`,
});
export function reference(path, title, topic, sections, { version, parent = true } = {}) {
  const links = [parent && '[API](/api)', `[Markdown](/${path}.md)`].filter(Boolean).join(' · ');
  const head = [version && `moot ${version}`, links].filter(Boolean).join(' · ');
  return {
    title, topic, context: inline(head),
    sections: sections.map(([heading, blocks, id]) => [heading, blocks.map(b => b.html).join(''), id]),
    markdown: [`# ${title}`, topic, version && `moot ${version}`, parent && '[API](/api)', ...sections.map(([heading, blocks, id]) => [
      id && `<a id="${id}"></a>`, heading && `## ${heading}`, ...blocks.map(b => b.md),
    ].filter(Boolean).join('\n\n'))].filter(Boolean).join('\n\n') + '\n',
  };
}
