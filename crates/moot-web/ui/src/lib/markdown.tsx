import { nameToEmoji } from "gemoji";
import type { Link as LinkNode, Nodes, Parents, PhrasingContent, Root, RootContent } from "mdast";
import { type ComponentProps, memo, type ReactNode, use } from "react";
import Markdown, { type Components } from "react-markdown";
import { Link } from "react-router";
import remarkGfm from "remark-gfm";
import type { Processor } from "unified";
import type { VFile } from "vfile";
import { CodeBlock } from "@/components/ui/code";
import { Icon } from "@/components/ui/icon";
import { Sideways } from "@/components/ui/sideways";
import { within } from "./address";
import { Reach } from "./focus";
import { moment } from "./format";
import { NamedContext, NamesContext, split } from "./mentions";
import { usePaneLink } from "./pane";
import { cn } from "./utils";

/** The kinds of address that a link can have. All else is text, also an address without a kind: `[x](/setup)`. */
const ADDRESS = /^(https?:\/\/|mailto:)/i;
const EMOJI = /(?<![\p{L}\p{N}_/@#:]):([a-z0-9_+-]+):/gu;
/** One emoji, with all that can hang on it: a skin, a sign, or others that make one picture with it. */
const FACE = String.raw`(?:\p{RI}{2}|[0-9#*]️?⃣|\p{ExtPict}(?:️|\p{EMod})?[\u{E0020}-\u{E007F}]*(?:‍\p{ExtPict}(?:️|\p{EMod})?)*)`;
const ONLY_EMOJI = new RegExp(String.raw`^\s*(?:${FACE}\s*){1,3}$`, "u");
/**
 * The parser calls itself for each level: 4 000 "> " in a row end the stack, and 8 000 characters of "+ " take more than a
 * second before that. Nobody writes 30 levels. Of marks without an end, such as "*a_*a_", it tries each with each.
 */
const TOO_DEEP = /(?:(?:>|[-+*][ \t]|\d+[.)][ \t])[ \t]*){30}|[*_~]{100}|(?:[*_~[][^*_~[]{0,4}){300}/;
/**
 * At each mark in an address it reads on to the end of the marks, to see whether the address ends there. 8 000 "]" after
 * "www.a" take ten seconds. Without an address they cost nothing: a test that prints a hundred dots is a common thing to paste.
 */
const LONG_END = /(?:[!"'),.:;?\]_*~]|&[a-z]+;){100}/i;
/**
 * It looks for the end of code up to the end of the text. Only where a backslash has taken the first of some backticks can it
 * look in vain each time: "\``" is a letter and the start of code, but never an end. An address with "_" in its last two parts
 * is none, which it finds at the end of it. Then the next one starts within it, where "www." comes after a "_".
 */
const VAIN = /\\``|_www\./gi;
/** The start or the end of a code block. Each block has a frame and a button of its own: a thousand of them hold up the page of whoever reads there. */
const FENCE = /^[^`~\n]{0,20}(?:```|~~~)/gm;
/** After "> " or "- " it asks of each line that follows whether it still belongs there, and looks through all that came before. */
const LINE = /\n/g;
const many = (text: string, what: RegExp, most: number) => (text.match(what)?.length ?? 0) > most;
const tooMuch = (text: string) => TOO_DEEP.test(text) || (/www\.|http/i.test(text) && LONG_END.test(text)) || many(text, VAIN, 50) || many(text, FENCE, 100) || many(text, LINE, 1000);

/** `:tada:` is the character. A name that is none stays as it is. */
const withEmoji = (text: string) => text.replace(EMOJI, (typed, name: string) => (Object.hasOwn(nameToEmoji, name) ? nameToEmoji[name]! : typed));

/** Text in which each line break is one. */
const lines = (text: string): PhrasingContent[] =>
  text.split("\n").flatMap((line, i): PhrasingContent[] => [...(i ? [{ type: "break" } as const] : []), ...(line ? [{ type: "text", value: line } as const] : [])]);

/** Whether one sees anything of it. */
const shows = (node: Nodes): boolean =>
  node.type === "thematicBreak" || ("value" in node && node.value.trim() !== "") || (node.type === "listItem" && node.checked != null) || ("children" in node && node.children.some(shows));

/** What the author typed there. */
const typed = (node: Nodes, source: string) => source.slice(node.position?.start.offset, node.position?.end.offset);

function change(node: Nodes, source: string, inLink: boolean): RootContent[] {
  switch (node.type) {
    case "text": {
      const text = lines(withEmoji(node.value));
      return inLink ? text : text.flatMap((part) => (part.type === "text" ? split(part.value) : [part]));
    }
    // Pictures would make the browser of every reader call the server of a stranger.
    case "image": {
      const text = { type: "text", value: node.alt || node.url } as const;
      if (inLink) return [text];
      return ADDRESS.test(node.url) ? [{ type: "link", url: node.url, children: [text] }] : lines(typed(node, source));
    }
    case "link":
      if (!ADDRESS.test(node.url)) return lines(typed(node, source));
      walk(node, source, true);
      return [shows(node) ? node : { ...node, children: [{ type: "text", value: node.url }] } satisfies LinkNode];
    // A message is no chapter of the page.
    case "heading":
      walk(node, source, inLink);
      return [{ type: "paragraph", children: [{ type: "strong", children: node.children }] }];
    default:
      walk(node, source, inLink);
      return [node as RootContent];
  }
}

function walk(node: Nodes, source: string, inLink = false) {
  if (!("children" in node)) return;
  const parent: Parents = node;
  parent.children = parent.children.flatMap((child) => change(child, source, inLink)) as typeof parent.children;
}

/** The end of the last line of text. Where there is none, as after code, a new one. */
function lastLine(tree: Root): PhrasingContent[] {
  let at: Parents = tree;
  for (;;) {
    const last: Nodes | undefined = at.children.at(-1);
    if (last?.type === "paragraph") return last.children;
    if (last?.type === "list" || last?.type === "listItem" || last?.type === "blockquote") at = last;
    else break;
  }
  const line: PhrasingContent[] = [];
  tree.children.push({ type: "paragraph", children: line });
  return line;
}

const EDITED = "text-xs whitespace-nowrap text-faint";
const at = (time: number) => `Edited ${moment(time)}`;

/** What Markdown is in moot: ui.md, section 6, "Text". */
function remarkChat(this: Processor, edited: number | null) {
  const data = this.data() as { micromarkExtensions?: object[] };
  // HTML is the letters that it is made of. A line such as `[1]: …` is for an address elsewhere in the text, and would not show.
  (data.micromarkExtensions ??= []).push({ disable: { null: ["htmlFlow", "htmlText", "definition", "gfmFootnoteDefinition", "gfmFootnoteCall", "gfmPotentialFootnoteCall"] } });
  return (tree: Root, file: VFile) => {
    const source = String(file);
    walk(tree, source);
    if (!shows(tree)) tree.children = [{ type: "paragraph", children: lines(source) }]; // such as "#" alone
    if (edited === null) return;
    const mark: PhrasingContent = { type: "emphasis", data: { hName: "span", hProperties: { className: [EDITED], title: at(edited) } }, children: [{ type: "text", value: "(edited)" }] };
    lastLine(tree).push({ type: "text", value: " " }, mark);
  };
}

/** The part of an address that this page itself shows: it is in the same workspace. */
function here(href: string) {
  if (!URL.canParse(href)) return;
  const { origin, pathname, search, hash } = new URL(href), path = within(pathname);
  // A path that starts with two slashes is, without what stands before it, the address of another server.
  return path && origin === location.origin && !/^\/([\/\\]|(api|files|hooks|mcp)(\/|$))/.test(path) ? path + search + hash : undefined;
}

/** Tab stops at a link only where `Reach` says so. */
const useStop = () => (use(Reach) ? undefined : -1);
const InPlace = (props: ComponentProps<typeof Link>) => <Link {...props} tabIndex={useStop()} />;
const Away = (props: ComponentProps<"a">) => <a {...props} target="_blank" rel="noopener noreferrer" tabIndex={useStop()} />;

type NameProps = { name: string; children: ReactNode };

/** `@anna`, when the server says that the message names her. Until it has the message we read it ourselves, and do not know who is in the channel. */
function Mention({ name, children }: NameProps) {
  const names = use(NamesContext), named = use(NamedContext), person = names?.people.get(name);
  const all = name === "channel", mine = person !== undefined && person.id === names?.me;
  const is = all ? names?.everyone : person && (named ? named.includes(person.id) : !mine && person.deactivated_at === null);
  if (!is) return children;
  const chip = {
    "data-slot": "mention",
    title: person?.name,
    // In a message that is for you it would be lost on its ground.
    className: cn("rounded-sm px-1 font-medium no-underline forced-colors:border", mine ? "bg-primary text-primary-foreground" : "bg-brand-soft text-link in-data-for-you:bg-background"),
    children,
  };
  return person && names?.here ? <PersonLink base={names.here} person={person.id} {...chip} /> : <span {...chip} />;
}

/** Its own part: it reads the address, and most names in a text are nobody. */
const PersonLink = ({ base, person, ...props }: { base: string; person: number } & Omit<ComponentProps<typeof InPlace>, "to">) => <InPlace {...usePaneLink(base, `u/${person}`)} {...props} />;

/** `#general`, when there is such a channel for you. */
function ChannelName({ name, children }: NameProps) {
  const id = use(NamesContext)?.channels.get(name);
  return id === undefined ? children : <InPlace to={`/c/${id}`}>{children}</InPlace>;
}

const components: Components = {
  // What `split` has made, and "(edited)".
  span: ({ node: _node, ...props }) => {
    const { "data-token": token, "data-name": name = "", children, ...rest } = props as ComponentProps<"span"> & { "data-token"?: string; "data-name"?: string };
    if (token === "mention") return <Mention name={name}>{children}</Mention>;
    if (token === "channel") return <ChannelName name={name}>{children}</ChannelName>;
    return <span {...rest}>{children}</span>;
  },
  a: ({ href = "", children }) => {
    const to = here(href), title = children === href ? undefined : href;
    return to ? <InPlace to={to} title={title}>{children}</InPlace> : <Away href={href} title={title}>{children}</Away>;
  },
  pre: ({ children }) => <CodeBlock>{children}</CodeBlock>,
  table: ({ children }) => <Sideways as="table">{children}</Sideways>,
  // The box of a task shows how it stands, where another list has its dot. It is no control.
  input: ({ checked }) => (
    <span role="img" aria-label={checked ? "Done" : "To do"} className="float-start -ms-5 me-1.5 mt-[calc((1lh-14px)/2)] grid size-3.5 place-items-center rounded-sm border border-control">
      {checked && <Icon name="check" className="size-3" />}
    </span>
  ),
};

function render(text: string, edited: number | null): ReactNode {
  const mark = edited !== null && <> <span className={EDITED} title={at(edited)}>(edited)</span></>;
  const faces = withEmoji(text);
  if (ONLY_EMOJI.test(faces)) return <p><span data-slot="message-emoji">{faces}</span>{mark}</p>;
  if (!tooMuch(text)) {
    try {
      return Markdown({ remarkPlugins: [remarkGfm, [remarkChat, edited]], components, urlTransform: (url) => (ADDRESS.test(url) ? url : ""), children: text });
    } catch { /* still too deep: one message must not take the conversation with it */ }
  }
  return <p className="whitespace-pre-wrap">{text}{mark}</p>;
}

type Props = {
  text: string;
  /** When it was changed last. */
  edited?: number | null;
  /** The people that it names, as the server says. Nothing while the server does not have it. */
  named?: number[];
  className?: string;
};

/** What holds blocks, or cells: they have a space between them, and the words of a line do not. */
const APART = ["root", "list", "listItem", "blockquote", "table", "tableRow"];
const textIn = (node: Nodes): string =>
  "value" in node ? node.value : node.type === "break" ? " " : "children" in node ? node.children.map(textIn).join(APART.includes(node.type) ? " " : "") : "";

/** What somebody wrote as words alone, for where it is not read but found. */
export function plain(text: string) {
  if (tooMuch(text)) return text;
  let words = "";
  try {
    Markdown({ remarkPlugins: [remarkGfm, [remarkChat, null], () => (tree: Root) => { words = textIn(tree); }], children: text });
  } catch { /* too deep */ }
  return words || text;
}

/** What somebody wrote, with its marks. Nothing in it runs, and nothing is loaded from elsewhere: there is no `rehype-raw`, and there must never be. */
export const MessageText = memo(function MessageText({ text, edited = null, named, className }: Props) {
  return <NamedContext value={named}><div data-slot="message-text" dir="auto" className={className}>{render(text, edited)}</div></NamedContext>;
});
