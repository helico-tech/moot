import type { ReactNode } from "react";
import { Icon, iconNames } from "@/components/ui/icon";

/** A ground, and every text that may stand on it (docs/design/ui.md, section 2). */
const GROUNDS: [string, string[]][] = [
  ["--bg", ["--text", "--text-dim", "--text-faint", "--link", "--danger", "--warn"]],
  ["--sidebar", ["--text", "--text-dim", "--text-faint", "--link", "--danger", "--warn"]],
  ["--hover", ["--text", "--text-dim", "--text-faint", "--link", "--danger", "--warn"]],
  ["--surface", ["--text", "--text-dim", "--text-faint", "--link", "--danger"]],
  ["--row-hover", ["--text", "--text-dim", "--text-faint", "--link"]],
  ["--accent-soft", ["--text", "--text-dim", "--text-faint", "--link"]],
  ["--code", ["--text", "--text-dim", "--text-faint"]],
  ["--selected", ["--text", "--text-dim"]],
  ["--danger-soft", ["--text", "--danger"]],
  ["--warn-soft", ["--text", "--warn"]],
  ["--mark", ["--text"]],
  ["--text", ["--bg"]],
  ["--accent-fill", ["--accent-text"]],
  ["--accent-fill-hover", ["--accent-text"]],
  ["--danger-fill", ["--accent-text"]],
  ["--scrim-image", ["--accent-text"]],
];

/** Colours that never carry text, and what they are for. */
const MARKS: [string, string][] = [
  ["--border", "hairlines"],
  ["--border-strong", "inputs, secondary buttons"],
  ["--control", "unchecked box, radio, switch, away ring"],
  ["--accent", "focus ring, unread line, checked control"],
  ["--ok", "active dot, “Copied” tick"],
  ["--shadow-color", "shadows"],
  ["--scrim", "behind dialogs and sheets"],
];

const TYPE: [string, string, string, string, string][] = [
  ["tag", "text-tag", "11/16, phone 12/16", "500, pills 600", "Bot"],
  ["small", "text-xs", "12/16, phone 13/18", "400, labels 500", "Last reply at 09:41"],
  ["ui", "text-sm", "14/20, phone 16/22", "400, buttons 500", "Create a channel"],
  ["message", "text-base", "15/22, phone 16/24", "400, author 600", "The new front rack is in. Have a look."],
  ["code", "text-code font-mono", "13/20, phone 14/20", "400", "moot serve --demo"],
  ["title", "text-title", "17/24", "600", "Notifications"],
  ["hero", "text-hero", "22/28", "600, −0.01em", "Set up moot"],
];

const SPACES = ["4px", "8px", "12px", "16px", "24px", "32px", "48px", "var(--gutter)"];

const RADII: [string, string, string][] = [
  ["rounded-sm", "4", "code, tag"],
  ["rounded-md", "6", "controls, rows"],
  ["rounded-lg", "8", "cards, menus"],
  ["rounded-xl", "12", "dialogs, sheets"],
  ["rounded-full", "full", "people, pills"],
];

const SHADOWS: [string, string][] = [
  ["shadow-sm", "message toolbar"],
  ["shadow-md", "menus, popovers, toasts"],
  ["shadow-lg", "dialogs, sheets"],
];

const colour = (token: string) => `var(${token})`;

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-12">
      <h2 className="mb-4 text-title">{title}</h2>
      {children}
    </section>
  );
}

/** A thing to look at, with its name and what it is for below it. */
function Sample({ name, use, children }: { name: string; use?: string; children: ReactNode }) {
  return (
    <figure className="flex flex-col">
      {children}
      <figcaption className="mt-2 text-xs">
        <span className="font-medium">{name}</span>
        {use && <span className="block text-muted-foreground">{use}</span>}
      </figcaption>
    </figure>
  );
}

/** `/kit/foundations`: what the components are made of. */
export default function Foundations() {
  return (
    <main className="mx-auto max-w-260 px-(--gutter) py-8">
      <h1 className="text-hero">Foundations</h1>
      <p className="mt-1 text-muted-foreground">The colours, type, distances and icons that every screen is made of.</p>

      <Section title="Colour">
        <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-4">
          {GROUNDS.map(([ground, texts]) => (
            <Sample key={ground} name={ground}>
              {/* --selected is seen on the sidebar, and --scrim-image over a picture. */}
              <div className="grow overflow-hidden rounded-lg border bg-sidebar">
                <ul className="h-full min-h-20 p-3" style={{ background: colour(ground) }}>
                  {texts.map((text) => <li key={text} style={{ color: colour(text) }}>{text}</li>)}
                </ul>
              </div>
            </Sample>
          ))}
        </div>
        <ul className="mt-8 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {MARKS.map(([token, use]) => (
            <li key={token} className="flex min-h-12 items-center gap-3">
              {["--bg", "--sidebar"].map((ground) => (
                <span key={ground} className="rounded-md border p-2" style={{ background: colour(ground) }}>
                  <span className="block size-6 rounded-sm" style={{ background: colour(token) }} />
                </span>
              ))}
              <span className="text-xs">
                <span className="font-medium">{token}</span>
                <span className="block text-balance text-muted-foreground">{use}</span>
              </span>
            </li>
          ))}
        </ul>
      </Section>

      <Section title="Type">
        <ul className="divide-y border-y">
          {TYPE.map(([name, classes, size, weight, text]) => (
            <li key={name} className="gap-4 py-3 sm:flex sm:items-baseline">
              <p className="shrink-0 text-xs text-muted-foreground sm:w-72">
                <span className="font-medium text-foreground">{name}</span> · {size} · {weight}
              </p>
              <p className={classes}>{text}</p>
            </li>
          ))}
          <li className="gap-4 py-3 sm:flex sm:items-baseline">
            <p className="shrink-0 text-xs text-muted-foreground sm:w-72">Weights, italic, tabular numbers</p>
            <p className="text-base">
              Regular <span className="font-medium">Medium</span> <span className="font-semibold">Semibold</span> <em>Italic</em>{" "}
              <span className="tabular-nums">09:41 11:11</span>
            </p>
          </li>
        </ul>
      </Section>

      <Section title="Spacing">
        <ul className="space-y-2">
          {SPACES.map((space) => (
            <li key={space} className="flex items-center gap-4">
              <span className="w-24 text-xs font-medium">{space.replace(/px$|^var\(|\)$/g, "")}</span>
              <span className="h-4 bg-control" style={{ width: space }} />
            </li>
          ))}
        </ul>
      </Section>

      <Section title="Radius">
        <div className="grid grid-cols-3 gap-6 sm:grid-cols-[repeat(5,6rem)]">
          {RADII.map(([shape, name, use]) => (
            <Sample key={name} name={name} use={use}>
              <div className={`size-20 border border-input bg-card ${shape}`} />
            </Sample>
          ))}
        </div>
      </Section>

      <Section title="Shadow">
        <div className="grid gap-12 sm:grid-cols-3 sm:gap-8">
          {SHADOWS.map(([shadow, use]) => (
            <Sample key={shadow} name={shadow} use={use}>
              <div className={`mb-6 h-20 rounded-lg border bg-card ${shadow}`} />
            </Sample>
          ))}
        </div>
      </Section>

      <Section title="Icons">
        <ul className="grid grid-cols-3 gap-x-4 gap-y-6 sm:grid-cols-6 lg:grid-cols-8">
          {iconNames.map((name) => (
            <li key={name}>
              <span className="flex items-end gap-2">
                <Icon name={name} /><Icon name={name} size={20} /><Icon name={name} size={24} />
              </span>
              <span className="mt-2 block text-xs text-muted-foreground">{name}</span>
            </li>
          ))}
        </ul>
      </Section>

      <Section title="Mark">
        <div className="flex flex-wrap items-end gap-6">
          {[16, 24, 40, 180].map((size) => (
            <Sample key={size} name={`${size}`}><img src="/favicon.svg" alt="" width={size} height={size} /></Sample>
          ))}
          <Sample name="With messages for you"><img src="/favicon-dot.svg" alt="" width={40} height={40} /></Sample>
        </div>
      </Section>
    </main>
  );
}
