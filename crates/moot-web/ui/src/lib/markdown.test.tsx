import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { afterEach, expect, test, vi } from "vitest";
import { HOSTILE } from "../../e2e/hostile";
import { Icon } from "@/components/ui/icon";
import { moment } from "./format";
import { MessageText, plain } from "./markdown";

/** What is in the box of the message, without the classes. */
const html = (text: string, edited: number | null = null) =>
  renderToStaticMarkup(<MemoryRouter><MessageText text={text} edited={edited} /></MemoryRouter>)
    .replace(/^<div data-slot="message-text" dir="auto">|<\/div>$/g, "").replaceAll(/ class="[^"]*"/g, "").replaceAll(/(?<=>)\n(?=<)|(?<=<br\/>)\n/g, "");
/** The letters that one reads, with a line for each break. */
const read = (text: string) =>
  html(text).replaceAll(/<br\/?>|<\/p>(?=.)/g, "\n").replaceAll(/<[^>]*>/g, "")
    .replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&quot;", '"').replaceAll("&#x27;", "'").replaceAll("&amp;", "&");
const link = (href: string, text: string, title = "") => `<a href="${href}"${title && ` title="${title}"`} target="_blank" rel="noopener noreferrer">${text}</a>`;

const TICK = renderToStaticMarkup(<Icon name="check" />).replace(/ class="[^"]*"/, "");

afterEach(() => vi.unstubAllGlobals());

test.each([
  ["**The rack** is in :tada:, says @daan in #website", "The rack is in 🎉, says @daan in #website"],
  ["# Plans\n\n- one\n- [two](https://example.com/three)\n\n> four\nfive", "Plans one two four five"],
  ["run `just ci`\nnow", "run just ci now"],
  ["| a | b |\n|---|---|\n| c | **d** |", "a b c d"],
  ["snake_case <b>x</b>", "snake_case <b>x</b>"],
  ["> ".repeat(100), "> ".repeat(100)],
])("%j without its marks", (text, words) => expect(plain(text)).toBe(words));

test.each<[string, string, string]>([
  ["plain", "Hello Ben", "<p>Hello Ben</p>"],
  ["bold, italic, strikethrough", "**a** __b__ *c* _d_ ~~e~~", "<p><strong>a</strong> <strong>b</strong> <em>c</em> <em>d</em> <del>e</del></p>"],
  ["no mark inside a word", "snake_case_name 2*3*4", "<p>snake_case_name 2<em>3</em>4</p>"],
  ["code", "run `just ci` now", "<p>run <code>just ci</code> now</p>"],
  ["nothing in code is a mark", "`**a** :tada: <b>`", "<p><code>**a** :tada: &lt;b&gt;</code></p>"],
  ["a line break is one", "one\ntwo", "<p>one<br/>two</p>"],
  ["an empty line starts a paragraph", "one\n\n\n\ntwo", "<p>one</p><p>two</p>"],
  ["a quote", "> one\n> two\n\nthree", "<blockquote><p>one<br/>two</p></blockquote><p>three</p>"],
  ["a list", "- one\n- two", "<ul><li>one</li><li>two</li></ul>"],
  ["a numbered list", "3. one\n4. two", `<ol start="3"><li>one</li><li>two</li></ol>`],
  ["tasks", "- [x] one\n- [ ] two", `<ul><li><span role="img" aria-label="Done">${TICK}</span> one</li><li><span role="img" aria-label="To do"></span> two</li></ul>`],
  ["a heading is a bold line", "# One\n### Two", "<p><strong>One</strong></p><p><strong>Two</strong></p>"],
  ["a table", "|a|b|\n|-|-|\n|1|2|", `<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>`],
  ["an address", "see https://a.example/x?b=1.", `<p>see ${link("https://a.example/x?b=1", "https://a.example/x?b=1")}.</p>`],
  ["an address without its start", "www.a.example", `<p>${link("http://www.a.example", "www.a.example", "http://www.a.example")}</p>`],
  ["a mail address", "sanne@a.example", `<p>${link("mailto:sanne@a.example", "sanne@a.example", "mailto:sanne@a.example")}</p>`],
  ["a link says where it goes", "[the **rack**](https://a.example)", `<p>${link("https://a.example", "the <strong>rack</strong>", "https://a.example")}</p>`],
  ["a link without a text", "[](https://a.example)", `<p>${link("https://a.example", "https://a.example")}</p>`],
  ["a picture is a link", "![rack](https://a.example/r.png)", `<p>${link("https://a.example/r.png", "rack", "https://a.example/r.png")}</p>`],
  ["a picture without a text", "![](https://a.example/r.png)", `<p>${link("https://a.example/r.png", "https://a.example/r.png")}</p>`],
  ["a picture in a link", "[![rack](https://b.example/r.png)](https://a.example)", `<p>${link("https://a.example", "rack", "https://a.example")}</p>`],
  ["an address of another kind is what was typed", "[a](/setup) [b](ftp://a.example)\n![c](file:///etc)", "<p>[a](/setup) [b](ftp://a.example)<br/>![c](file:///etc)</p>"],
  ["emoji by name", "done :tada: :+1: :nothing: :constructor: 10:30:45", "<p>done 🎉 👍 :nothing: :constructor: 10:30:45</p>"],
  ["only emoji", "🎉 :+1:", `<p><span data-slot="message-emoji">🎉 👍</span></p>`],
  ["three with all that hangs on them", "👩🏽‍🔧❤️🇳🇱", `<p><span data-slot="message-emoji">👩🏽‍🔧❤️🇳🇱</span></p>`],
  ["four are text", "🎉🎉🎉🎉", "<p>🎉🎉🎉🎉</p>"],
  ["digits are no emoji", "42", "<p>42</p>"],
  ["HTML is letters, and marks in it are marks", "<b>**a**</b>\n<!-- b --> &lt;", "<p>&lt;b&gt;<strong>a</strong>&lt;/b&gt;<br/>&lt;!-- b --&gt; &lt;</p>"],
  ["what would not show is what was typed", "[note]: later", "<p>[note]: later</p>"],
  ["nor would this", "[^1]: later", "<p>[^1]: later</p>"],
  ["nor a mark alone", "#", "<p>#</p>"],
  ["nor a list of nothing", "-", "<p>-</p>"],
])("%s", (_, text, expected) => expect(html(text)).toBe(expected));

test("lines of code keep their spaces, and have a button to copy them", () => {
  const block = html("```sh\nif a; then\n  b  <c>\nfi\n```");
  expect(block).toContain(`<pre><code>if a; then\n  b  &lt;c&gt;\nfi\n</code></pre>`);
  expect(block).toContain(`aria-label="Copy code"`);
});

test("a message with a few hundred lines, or with some code blocks, keeps its marks", () => {
  expect(html(`- ${"a line\n".repeat(900)}`)).toContain("<li>");
  expect(html("```\na\n```\n".repeat(40))).toContain("<pre>");
  expect(html(`**Failed:**\n\n\`\`\`\n${".".repeat(150)}F\n\`\`\``)).toContain("<pre>");
});

test("a link into this workspace opens in place, but not one to a file, to another workspace or to the server", () => {
  expect(html("https://chat.example.com/test/c/1?m=2")).toBe(`<p><a href="/c/1?m=2" data-discover="true">https://chat.example.com/test/c/1?m=2</a></p>`);
  for (const other of [
    "https://chat.example.com/test/files/1/a.pdf", "https://chat.example.com.evil.example/test/c/1", "http://chat.example.com/test/c/1", "https://chat.example.com/test//evil.example/c/1",
    "https://chat.example.com/other/c/1", "https://chat.example.com/tests/c/1", "https://chat.example.com/login",
  ]) expect(html(other)).toContain(`target="_blank"`);
});

test("(edited) stands after the last word", () => {
  const mark = ` <span title="Edited ${moment(1000)}">(edited)</span>`;
  for (const [text, before, after] of [
    ["one\n\ntwo", "<p>one</p><p>two", "</p>"],
    ["# one", "<p><strong>one</strong>", "</p>"],
    ["- one\n- two", "<ul><li>one</li><li>two", "</li></ul>"],
    ["> one", "<blockquote><p>one", "</p></blockquote>"],
    ["🎉", `<p><span data-slot="message-emoji">🎉</span>`, "</p>"],
  ] as const) expect(html(text, 1000)).toBe(before + mark + after);
  expect(html("```\na\n```", 1000)).toMatch(/<p> <span title="[^"]*">\(edited\)<\/span><\/p>$/);
});

/** Whatever was typed, only these come of it. */
const TAGS = /<(?!\/?(p|br|strong|em|del|code|pre|ul|ol|li|blockquote|table|thead|tbody|tr|th|td|hr|span|a|div|button|svg|path|rect|circle)[\s/>])/;

test.each(HOSTILE)("%j is only text", (text) => {
  const out = html(text);
  expect(out).not.toMatch(TAGS);
  expect(out).not.toMatch(/<[^>]*\s(on\w+|src|srcdoc|style)=/i);
  for (const [, href] of out.matchAll(/href="([^"]*)"/g)) expect(href).toMatch(/^https:\/\//);
  // A picture from elsewhere is a link. All else is what was typed: `&colon;` too, though Markdown knows it.
  expect(read(text)).toBe(text.startsWith("![") ? "x" : text.replace("\0", "\ufffd"));
});

const RUNS = ["*", "[", "[a](", "> ", "+ ", "1. ", "**", "_", "~", "`", "![", "|", "- [ ] ", "<", "&", "# ", "\\", ":a", "www.", "a@", "[a", "(", "*a_", "a*_", "[a]*b_", "***a_ ", "> - ", "*_\n", "`` \\", "``\\", "`\\`", "``a\\", "``\n`", "_www.1.", "www.a_", "_www.www.", "@a ", "@.", "#a", "#a#", "@a@"];
/** Lines without a mark, which belong to what stands before the first one. */
const LINES = ["> ", "- "].map((before) => [before, "a\n", ""]);
/** Marks after an address, of which each could be its end. */
const ENDS = ["!", "]", "\":", "&a;"].map((part) => ["www.a", part, "b"]).concat([["a@b.example", ".", "b"], ["a@b.example", "!", "b"]]);
test.each([...RUNS.map((part) => ["", part, ""]), ...ENDS, ...LINES])("%j and %j over and over takes no time", (before, part, after) => {
  const text = before + part!.repeat(8000).slice(0, 8000 - before!.length - after!.length) + after;
  let out = "";
  const took = () => { const start = performance.now(); out = html(text); return performance.now() - start; };
  // The best of three: a busy machine is not a slow text.
  expect([took, took, took].some((time) => time() < 500)).toBe(true);
  expect(out.length).toBeGreaterThan(100);
});
