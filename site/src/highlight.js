// Colours for code, put in while the site is built. It knows as much of each language as the examples on this site use.
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
// The first that fits at a place counts. k: a word of the language or a command, s: text, n: a name or an option, v: a value, c: a comment.
const json = [['n', /"(?:[^"\\\n]|\\.)*"(?=\s*:)/y], ['s', /"(?:[^"\\\n]|\\.)*"?/y], ['v', /\b(?:true|false|null|\d+)\b/y]];
const rules = {
  json,
  js: [
    ['c', /\/\/.*/y], ['s', /'(?:[^'\\\n]|\\.)*'|`[^`]*`/y], ['k', /\b(?:const|await|async|return|if|new)\b/y],
    ['v', /\b(?:true|false|null|\d+)\b/y], ['n', /\b[A-Za-z]\w*(?=\()/y], ['', /[\w$]+/y],
  ],
  toml: [['c', /#.*/y], ['n', /^\w+(?=\s*=)/my], ['s', /"[^"\n]*"/y], ['v', /\b(?:true|false|\d+)\b/y]],
  sh: [
    ['s', /"(?:[^"\\]|\\.)*"|'[^']*'/y], ['v', /\$\w+/y], ['n', /\b[A-Z_]+(?==)/y], ['n', /(?<=\s)--?[A-Za-z][\w-]*/y],
    ['k', /(?<=^|[|] |&& |&&\n {2}|[|]\n {2}|sudo |^[A-Z_]+=\S+ )(?![A-Z_]+=)[./\w][^\s]*/my], ['', /[^\s"'$|&]+/y],
  ],
};
// The line after a \ goes on with the command before it, so its first word is no command.
const goesOn = (text, at) => /\\\n$/.test(text.slice(0, at));
export function highlight(text, language) {
  if (!rules[language]) return esc(text);
  let html = '', at = 0;
  next: while (at < text.length) {
    for (const [kind, rule] of rules[language]) {
      rule.lastIndex = at;
      const found = rule.exec(text)?.[0];
      if (!found || (kind === 'k' && language === 'sh' && goesOn(text, at))) continue;
      html += kind ? `<span class="h${kind}">${esc(found)}</span>` : esc(found);
      at += found.length;
      continue next;
    }
    html += esc(text[at++]);
  }
  return html;
}
