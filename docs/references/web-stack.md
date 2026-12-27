# Web stack

How to use moot's web libraries. Every block below is cut from a program that was compiled and run on
24 December 2026 with Node 26.15.1 and npm 11.21.3 on macOS 27.3. What did not run is under
[not checked](#not-checked). A comment with `…` marks a cut. The rules come from the
[contract](../design/contract.md) and the [UI page](../design/ui.md); this page says how to write them.

The program had the seven components below, a 10,000-row message list, a live channel, Markdown and a service
worker, against a small stand-in server that follows the contract's stream rules. 46 Vitest and 101 Playwright
tests passed. Paths are inside `crates/moot-web/ui/`. Where the program and the design pages differ, the design pages win.

## Versions

`package.json`. Each number is the newest release, and the one in the lock file.

```json
{
  "name": "moot-ui",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "vite",
    "build": "tsc --noEmit && vite build && node scripts/gzip.mjs",
    "test": "vitest run"
  },
  "dependencies": {
    "@base-ui/react": "^1.10.0",
    "@fontsource-variable/inter": "^5.3.2",
    "@tanstack/react-query": "^5.108.9",
    "@tanstack/react-virtual": "^3.15.4",
    "class-variance-authority": "^0.7.1",
    "cn": "^0.5.2",
    "gemoji": "^8.1.0",
    "react": "^19.3.1",
    "react-dom": "^19.3.1",
    "react-markdown": "^10.1.0",
    "react-router": "^8.5.5",
    "remark-gfm": "^4.0.1",
    "tw-animate-css": "^1.5.0"
  },
  "devDependencies": {
    "@axe-core/playwright": "^4.14.1",
    "@playwright/test": "^1.66.1",
    "@tailwindcss/vite": "^4.3.5",
    "@types/node": "^26.6.12",
    "@types/react": "^19.3.4",
    "@types/react-dom": "^19.3.0",
    "@vitejs/plugin-react": "^6.4.0",
    "tailwindcss": "^4.3.5",
    "typescript": "^7.1.2",
    "vite": "^8.4.6",
    "vitest": "^5.1.2"
  }
}
```

The other scripts are in [release, section 3](../design/release.md#3-the-justfile).

| Package | For |
|---|---|
| `class-variance-authority`, `cn`, `tw-animate-css` | what shadcn/ui's components import; `cn` replaces `clsx` and `tailwind-merge` |
| `react-markdown`, `remark-gfm`, `gemoji` | message text, `:tada:` |
| `@fontsource-variable/inter` | Inter as files, so nothing loads from another server |
| `@axe-core/playwright` | the checks `contrast` and `unnamed` of the [UX scan](../design/testing.md#7-the-ux-scan) |

Left out on purpose:

| Package | Why |
|---|---|
| `cmdk` (shadcn's `command`) | brings 16 Radix packages. Use Base UI's Autocomplete ([below](#the-command-palette)) |
| `lucide-react` | moot has its own icons. `tsc` fails until an added component stops importing it |
| `openapi-typescript` | needs TypeScript 5; run it with `npx` ([below](#types-and-calls)) |
| `shadcn` | the CLI runs with `npx`; the CSS it wants is `styles/shadcn.css` ([below](#tokens-and-theme)) |

## Project files

`tsconfig.json`, one file:

```json
{
  "compilerOptions": {
    "target": "ES2024",
    "lib": ["ES2024", "DOM", "DOM.Iterable"],
    "module": "ESNext",
    "moduleResolution": "bundler",
    "jsx": "react-jsx",
    "strict": true,
    "noUncheckedIndexedAccess": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "noFallthroughCasesInSwitch": true,
    "verbatimModuleSyntax": true,
    "erasableSyntaxOnly": true,
    "moduleDetection": "force",
    "skipLibCheck": true,
    "noEmit": true,
    "types": ["vite/client", "node"],
    "paths": { "@/*": ["./src/*"] }
  },
  "include": ["src", "e2e", "vite.config.ts", "playwright.config.ts"]
}
```

`vite.config.ts`. The proxy passes the WebSocket too (`ws: true`), and the server sees the same `Origin` and
`Host`, so its origin check works in development.

```ts
import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The same variable the server reads, so `just dev` sets it once.
const backend = `http://${process.env.MOOT_ADDR ?? "127.0.0.1:8585"}`;
// changeOrigin stays off: the server then sees Host = the dev address, the same as Origin.
const toBackend = { target: backend, changeOrigin: false };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src") } },
  build: { outDir: "dist", emptyOutDir: true, assetsInlineLimit: 0 },
  server: {
    port: 5173,
    strictPort: true,
    // Those of the server and of each workspace. Not `/src/api/`, which is ours.
    proxy: { "^/([a-z][a-z0-9-]*/)?api/v1/": { ...toBackend, ws: true }, "^/[a-z][a-z0-9-]*/(files/|hooks/|mcp$)": toBackend, "^/mcp$": toBackend, "/healthz": toBackend },
  },
  test: { environment: "node", include: ["src/**/*.test.{ts,tsx}"] },
});
```

- `tsc` 7 is a separate step in `build`. Vite does not check types.
- `assetsInlineLimit: 0`: small files stay files, so a CSP without `data:` fonts works.
- Proxy `/files/` with the last slash. `/files` alone also catches a page of the app with that name.
- `erasableSyntaxOnly` refuses `constructor(private x: number)`. Write the field out.

`index.html`, the part in `<head>`:

```html
    <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover, interactive-widget=resizes-content" />
    <meta name="theme-color" media="(prefers-color-scheme: light)" content="#f6f6f8" />
    <meta name="theme-color" media="(prefers-color-scheme: dark)" content="#141518" />
    <link rel="manifest" href="/manifest.webmanifest" />
    <link rel="icon" href="/favicon.svg" type="image/svg+xml" />
    <link rel="apple-touch-icon" href="/apple-touch-icon.png" />
    <script src="/theme.js"></script>
```

`scripts/gzip.mjs`. The binary holds and sends the packed files as they are ([Rust note](rust-stack.md#the-web-app-in-the-binary)):

```js
// Runs after `vite build`: writes app.js.gz next to app.js. The binary embeds only the small one.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

for (const file of readdirSync("dist", { recursive: true })) {
  if (/\.(js|css)$/.test(file)) writeFileSync(`dist/${file}.gz`, gzipSync(readFileSync(`dist/${file}`), { level: 9 }));
}
```

React Router 8: everything comes from the package `react-router`. A page made with
`lazy(() => import("./SomePage"))` gets its own file in the build. After an upgrade that file is gone. Reloading on
`vite:preloadError` is not enough: a file that never comes reloads the page without end, and with the network gone the browser's
error page takes the place of the app. Use `late` from `app/Pane.tsx`, which asks again after a failure: Chromium and WebKit then
ask the server again (run). `lazy` keeps a failure for good. And it holds back a part that is there already: what stands in its
place, once drawn, stays for 300 ms (run). `late` shows the part in the next frame, and its `fetch` gets it before it is shown.

`useBlocker` and `unstable_usePrompt` need the data router, and fail under `BrowserRouter`. `app/Guarded.tsx` puts a navigator that asks in
`UNSAFE_NavigationContext` instead: `Link`, `Navigate` and `useNavigate` all take it from there. A step back or forward does not
come by it: `app/back.ts`. Look at both when the router is upgraded.

`useTransitions={false}`: by itself the router wraps every change of the address in `startTransition`. The address is
then the new one while the old page still stands there and takes what comes in, for more than 100 ms on a slow machine: a message
that arrived after a press on another channel was marked read (seen in WebKit). Without it the new page is there before the next event.

`app/Router.tsx` is `BrowserRouter` with one thing more: on a phone the change is made in `document.startViewTransition`, so that
pages slide. `<Link viewTransition>` does nothing without the data router. It is made of `Router` and `UNSAFE_createBrowserHistory`,
as `BrowserRouter` is: look at it when the router is upgraded. The browser takes a frame or two before it makes the change, in
which the old page still stands there: `isLeft` (`lib/slide.ts`) keeps what comes in then from being marked read. `ready` rejects
when a second one takes the place of the first; the change of the first is made all the same, before that of the second. While it
runs, 220 ms at most, nothing on the page takes a press, whatever `pointer-events` says (run in Chromium). Playwright's `tap` waits for
that by itself; a finger sent over the debugging protocol has to wait until `<html>` has no `data-slide`.

The contract's CSP lets the page and a dialog work in Chromium and WebKit, with no inline script or style from us:

```
default-src 'none';
script-src 'self';
style-src 'self';
img-src 'self' blob: data:;
font-src 'self';
connect-src 'self';
media-src 'self';
manifest-src 'self';
worker-src 'self';
base-uri 'none';
form-action 'self';
frame-ancestors 'none'
```

Some Base UI parts (scroll area, select) add a `<style>`, which this policy refuses. `<CSPProvider disableStyleElements>`
from `@base-ui/react/csp-provider`, around the app once, stops that. It ran in Chromium and WebKit with the select
and the seven components below, not with the scroll area.

## shadcn/ui on Base UI

Paste `package.json`, `tsconfig.json`, `vite.config.ts`, this `components.json`, the [styles](#tokens-and-theme) and
`lib/utils.ts`. Then no `shadcn init` is needed, and `add` changes neither the CSS nor `package.json`.

```json
{
  "$schema": "https://ui.shadcn.com/schema.json",
  "style": "base-nova",
  "rsc": false,
  "tsx": true,
  "tailwind": {
    "config": "",
    "css": "src/styles/index.css",
    "baseColor": "neutral",
    "cssVariables": true,
    "prefix": ""
  },
  "iconLibrary": "lucide",
  "rtl": false,
  "aliases": {
    "components": "@/components",
    "utils": "@/lib/utils",
    "ui": "@/components/ui",
    "lib": "@/lib",
    "hooks": "@/hooks"
  },
  "menuColor": "default",
  "menuAccent": "subtle",
  "registries": {}
}
```

```sh
npm install
npx --yes shadcn@4.24.1 add button dialog dropdown-menu popover tooltip tabs input --yes
npx tsc --noEmit      # names each lucide-react import to replace
```

`base-nova` is the style on Base UI. Every file lands in `src/components/ui/`. Our tokens carry shadcn/ui's names, so no class is
renamed ([UI, section 2](../design/ui.md#2-tokens)).

Change by hand, in the same commit:

| File | Change | Why |
|---|---|---|
| `dialog.tsx`, `dropdown-menu.tsx` | `XIcon`, `CheckIcon`, `ChevronRightIcon` become `<Icon name="…" />` | no icon library |
| all | `from "cn"` becomes `from "@/lib/utils"` | below |
| `dialog.tsx` | `bg-black/10` becomes `bg-scrim` | no such colour here |
| `button.tsx`, variant `default` | `hover:bg-primary/80` becomes `hover:bg-primary-hover` | our hover is darker, not see-through |
| `button.tsx`, variant `destructive` | red text on a red tint becomes `border-destructive/40 text-destructive hover:bg-danger-fill hover:text-primary-foreground` | the tint is 4.1:1 on hover in light |
| `button.tsx`, variant `link` | `text-primary` becomes `text-link` | a link has its own blue |
| `tabs.tsx`, trigger | `text-foreground/60` becomes `text-muted-foreground` | 4.2:1 in light; axe refuses it |
| `button.tsx`, `tabs.tsx` | add `tap-44 relative` | 44 px targets on a phone |
| `button.tsx`, `input.tsx`, `dropdown-menu.tsx` | add `max-md:h-11`, `max-md:min-h-11` | the same |

- **Adding to a file that exists hangs.** `add --yes` still asks "Overwrite?" for a file you changed. With
  `yes n | npx --yes shadcn@4.24.1 add select --yes` it keeps your files and adds the new one.
- **Use `cn` from `@/lib/utils`, never from `"cn"`.** Out of the box, `cn("text-title", "text-muted-foreground")` returns only
  `text-muted-foreground`: it takes our size for a colour. This tells it:

```ts
import { createCn } from "cn/config";

/** Joins class names; of two that clash the last wins. It must know our text sizes: to it, an unknown
    text-<name> is a colour, and cn("text-title", "text-muted-foreground") would drop the size. */
export const cn = createCn({
  extend: { classGroups: { "font-size": [{ text: ["tag", "code", "title", "hero"] }] } },
});
```

A trigger takes our button through `render`:

```tsx
<DialogTrigger render={<Button />}>Create a channel</DialogTrigger>
<TooltipTrigger render={<Button variant="ghost" size="icon" aria-label="More" />}><Icon name="more" /></TooltipTrigger>
```

`<TooltipProvider delay={400}>` goes around the app once. Esc, the return of focus to the trigger, and the arrow keys of
the palette work with no code of ours.

### The command palette

`components/ui/palette.tsx`: Base UI's Autocomplete, always open (`open inline`), in Base UI's Dialog. The list itself is `command-list.tsx`,
which the completions of the composer share. What there is comes from `features/palette/`, which also searches: `mode="none"`.

- Base UI gives a dialog the focus a frame after it opens. Who types on right behind Mod+K would lose a letter (seen in WebKit), so the field takes it
  in a layout effect. Base UI then takes the field for what had the focus before, so `finalFocus` has to say what really had it.
- `Autocomplete.Empty` shows only when `items` has no group at all: leave out the empty ones.
- `Combobox.useFilter({ sensitivity: "base" })` does not see punctuation: every label "contains" `#`. `lib/find.ts` compares a text of nothing else as it is.
- `finalFocus` goes on to the first control inside of what it is given. For a page, `giveBack` in `lib/focus.ts` gives the focus to all of it.

The row in use is `bg-selected`, as in every `command-list` of the UI page.

## Tokens and theme

`styles/index.css` is the entry:

```css
/* Classes come from the app alone. The tests are full of words that Tailwind would take for one. */
@import "tailwindcss" source("..");
@source not "../**/*.test.ts";
@import "tw-animate-css";
@import "@fontsource-variable/inter";
@import "@fontsource-variable/inter/wght-italic.css";
@import "./shadcn.css";
@import "./tokens.css";

/* dark: follows the system unless <html data-theme> forces a side. */
@custom-variant dark {
  &:where([data-theme="dark"], [data-theme="dark"] *) { @slot; }
  @media (prefers-color-scheme: dark) {
    &:where(:root:not([data-theme="light"]), :root:not([data-theme="light"]) *) { @slot; }
  }
}

/* On a phone, a finger-sized target around a control that stays small to the eye. Needs position. */
@utility tap-44 {
  @variant max-md {
    &::before { content: ""; position: absolute; inset: 50% auto auto 50%; width: 100%; height: 100%; min-width: 44px; min-height: 44px; transform: translate(-50%, -50%); }
  }
}

@layer base {
  * { @apply border-border outline-ring/50; }
  html { @apply font-sans; }
  body { @apply bg-background text-foreground text-sm antialiased; }
}
/* … */
@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { animation-duration: 0.01ms !important; transition-duration: 0s !important; }
}
```

`styles/tokens.css`. The values are the table in [UI, section 2](../design/ui.md#2-tokens).

```css
/* light-dark() picks the side from color-scheme, so a theme is one property. */
:root {
  color-scheme: light dark;
  --bg: light-dark(#ffffff, #191a1e);
  --sidebar: light-dark(#f6f6f8, #141518);
  /* … */
  --selected: light-dark(color-mix(in srgb, #2f6be0 12%, transparent), color-mix(in srgb, #5b8df0 22%, transparent));
  /* … */
  --secondary: var(--hover); --foreground: var(--text); /* button.tsx mixes these two */
}
:root[data-theme="light"] { color-scheme: light; }
:root[data-theme="dark"] { color-scheme: dark; }

/* Only these exist: bg-red-500, text-4xl and shadow-xl make no CSS. The names are shadcn/ui's, so its components fit as they are. */
@theme {
  --color-*: initial; --text-*: initial; --radius-*: initial; --shadow-*: initial; --breakpoint-*: initial;

  --breakpoint-sm: 43.75rem; --breakpoint-md: 43.75rem; /* 700 px. In rem: Tailwind sorts breakpoints by unit. */
  --breakpoint-lg: 68.75rem; /* 1100 px */

  --radius-sm: 4px; --radius-md: 6px; --radius-lg: 8px; --radius-xl: 12px;

  --text-tag: 0.6875rem; --text-tag--line-height: 1rem;
  --text-xs: 0.75rem; --text-xs--line-height: 1rem;          /* small */
  --text-sm: 0.875rem; --text-sm--line-height: 1.25rem;      /* ui */
  --text-base: 0.9375rem; --text-base--line-height: 1.375rem; /* message */
  --text-code: 0.8125rem; --text-code--line-height: 1.25rem;
  --text-title: 1.0625rem; --text-title--line-height: 1.5rem;
  --text-hero: 1.375rem; --text-hero--line-height: 1.75rem;

  --font-sans: "Inter Variable", system-ui, sans-serif;
  --font-mono: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
}
@theme inline {
  /* shadcn/ui's names */
  --color-background: var(--bg); --color-foreground: var(--text);
  --color-card: var(--surface); --color-card-foreground: var(--text);
  --color-popover: var(--surface); --color-popover-foreground: var(--text);
  --color-primary: var(--accent-fill); --color-primary-hover: var(--accent-fill-hover); --color-primary-foreground: var(--accent-text);
  --color-secondary: var(--hover); --color-secondary-foreground: var(--text);
  --color-muted: var(--hover); --color-muted-foreground: var(--text-dim);
  --color-accent: var(--hover); --color-accent-foreground: var(--text);
  --color-destructive: var(--danger);
  --color-border: var(--border); --color-input: var(--border-strong); --color-ring: var(--accent);
  /* our own */
  --background-color-code: var(--code); /* not --color-code: text-code would be that colour, and not the size */
  --color-sidebar: var(--sidebar); --color-control: var(--control); --color-faint: var(--text-faint);
  --color-row-hover: var(--row-hover); --color-selected: var(--selected); --color-link: var(--link);
  --color-brand: var(--accent); --color-brand-soft: var(--accent-soft);
  --color-danger-fill: var(--danger-fill); --color-danger-soft: var(--danger-soft);
  --color-warn: var(--warn); --color-warn-soft: var(--warn-soft); --color-ok: var(--ok); --color-mark: var(--mark);
  --color-scrim: var(--scrim); --color-scrim-image: var(--scrim-image);
  --shadow-sm: 0 2px 8px var(--shadow-color); --shadow-md: 0 8px 24px var(--shadow-color); --shadow-lg: 0 18px 48px var(--shadow-color);
}
/* The phone's sizes. The classes stay the same. */
@media (width < 43.75rem) {
  :root {
    --text-tag: 0.75rem;
    --text-xs: 0.8125rem; --text-xs--line-height: 1.125rem;
    --text-sm: 1rem; --text-sm--line-height: 1.375rem; /* under 16 px iOS zooms into a field */
    --text-base: 1rem; --text-base--line-height: 1.5rem;
    --text-code: 0.875rem;
  }
}
```

`styles/shadcn.css` holds the state variants that the components use (`data-open:`, `data-checked:` …). It is cut from
what `npx shadcn@4.24.1 eject` writes; the rest of that file (scroll fades, accordions) is not needed.

```css
/* The state variants of shadcn/tailwind.css (shadcn 4.24.1), ejected. */
@custom-variant data-open {
  &:where([data-state="open"]),
  &:where([data-open]:not([data-open="false"])) {
    @slot;
  }
}

@custom-variant data-closed {
  &:where([data-state="closed"]),
  &:where([data-closed]:not([data-closed="false"])) {
    @slot;
  }
}

@custom-variant data-checked {
  &:where([data-state="checked"]),
  &:where([data-checked]:not([data-checked="false"])) {
    @slot;
  }
}

@custom-variant data-unchecked {
  &:where([data-state="unchecked"]),
  &:where([data-unchecked]:not([data-unchecked="false"])) {
    @slot;
  }
}

@custom-variant data-selected {
  &:where([data-selected="true"]) {
    @slot;
  }
}

@custom-variant data-disabled {
  &:where([data-disabled="true"]),
  &:where([data-disabled]:not([data-disabled="false"])) {
    @slot;
  }
}

@custom-variant data-active {
  &:where([data-state="active"]),
  &:where([data-active]:not([data-active="false"])) {
    @slot;
  }
}

@custom-variant data-horizontal {
  &:where([data-orientation="horizontal"]) {
    @slot;
  }
}

@custom-variant data-vertical {
  &:where([data-orientation="vertical"]) {
    @slot;
  }
}
```

- `light-dark()` follows `color-scheme`, so forcing a theme changes one property. No colour is written twice.
- With `--color-*: initial` a wrong name makes no CSS and no error: `bg-red-500`, `bg-white`, `text-4xl`, `rounded-2xl` and
  `shadow-xl` all vanish without a word. `rounded-full`, `bg-transparent` and `text-current` still work.
- The `Inter fallback` face of the UI page is not in this block. It came with M0-04, in `styles/tokens.css`.
- **Reduced motion: `transition-duration` must be `0s`.** The common `0.01ms` turns on a transition for every property
  of every element. It made list rows land in the wrong place and read-back colours wrong.
- Breakpoints in `rem`. Tailwind sorts them by unit, so `700px` lands in the wrong order.

The theme switch. `public/theme.js` runs before the first paint, `app/theme.ts` calls it later:

```js
// Loaded in <head> before the first paint, as a file because the CSP allows no inline script.
// The two <meta name="theme-color"> hold --sidebar for light and for dark; a forced theme needs its own in both.
{
  const root = document.documentElement;
  const metas = Object.fromEntries(["light", "dark"].map((side) => [side, document.querySelector(`meta[name="theme-color"][media*="${side}"]`)]));
  const colour = { light: metas.light.content, dark: metas.dark.content };
  window.applyTheme = (theme) => {
    const forced = theme === "light" || theme === "dark" ? theme : null;
    if (forced) root.dataset.theme = forced;
    else delete root.dataset.theme;
    for (const side of ["light", "dark"]) metas[side].content = colour[forced ?? side];
  };
  try { window.applyTheme(localStorage.getItem("moot.theme")); } catch { /* storage blocked: follow the system */ }
}
```

```ts
export type Theme = "system" | "light" | "dark";
declare global {
  interface Window { applyTheme: (theme: Theme) => void } // public/theme.js
}

export function getTheme(): Theme {
  const theme = document.documentElement.dataset.theme;
  return theme === "light" || theme === "dark" ? theme : "system";
}

export function setTheme(theme: Theme) {
  window.applyTheme(theme);
  localStorage.setItem("moot.theme", theme);
}
```

Proven: system in both schemes, forced both ways, a reload, the `dark:` variant, the browser bar's colour. Only
`inter-latin-wght-normal.woff2` is fetched for English text.

## The message list

TanStack Virtual 3.15 has what a chat needs: `anchorTo: "end"`, `followOnAppend`, `scrollEndThreshold`,
`scrollToEnd`. No other library is needed. `features/conversation/MessageList.tsx`, whole:

```tsx
import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type ReactNode, type Ref, type UIEvent } from "react";

const END = 40; // px from the end that still count as the end

export type MessageListHandle = {
  /** Scrolls a loaded message to the middle. False when it is not loaded. */
  jumpTo: (id: number) => boolean;
  toLatest: () => void;
};

type Row = { id: number; user_id: number; nonce: string | null };
// Not the index: it shifts when older rows arrive. Not the id alone: my own message gets one when the server answers.
const keyOf = (m: Row) => (m.nonce === null ? m.id : `${m.user_id}/${m.nonce}`);

type Props<T extends Row> = {
  messages: T[]; // oldest first
  row: (message: T) => ReactNode;
  hasOlder?: boolean;
  loadOlder?: () => void;
  onAtEnd?: (atEnd: boolean) => void;
  ref?: Ref<MessageListHandle>;
};

export function MessageList<T extends Row>({ messages, row, hasOlder = false, loadOlder, onAtEnd, ref }: Props<T>) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useVirtualizer({
    count: messages.length,
    getScrollElement: () => scroller.current,
    getItemKey: (i) => keyOf(messages[i]!),
    estimateSize: () => 56,
    overscan: 8,
    anchorTo: "end", // older rows on top, and rows that grow, leave the view in place
    followOnAppend: true, // a new last row is followed, but only from the end
    scrollEndThreshold: END,
  });

  // True when no scroll of ours is on its way. A jump aims at an index: rows added above while it
  // runs would move its target, so older rows wait for it. The same goes for the first scroll down.
  const [still, setStill] = useState(false);
  const command = useRef(0);
  const scroll = useCallback((start: (options: { onSettled: () => void }) => void) => {
    const run = ++command.current;
    setStill(false);
    start({ onSettled: () => { if (run === command.current) setStill(true); } });
  }, []);
  const toEnd = useCallback(() => scroll((o) => list.scrollToEnd(o)), [scroll, list]);

  // TanStack follows new and growing rows, not a list box that shrinks (a taller composer, the
  // phone's keyboard). So remember "at the end" from the last scroll and go back there.
  const pinned = useRef(true);
  const height = useRef(0);
  useLayoutEffect(() => {
    const el = scroller.current!;
    toEnd();
    const box = new ResizeObserver(() => {
      height.current = el.clientHeight;
      if (pinned.current) toEnd();
    });
    box.observe(el);
    return () => box.disconnect();
  }, [toEnd]);

  // From the element, not list.isAtEnd(): React calls this before the virtualizer has heard the
  // scroll. A new height means the observer has yet to run, and the gap is the resize, not the reader.
  const onScroll = ({ currentTarget: el }: UIEvent<HTMLElement>) => {
    if (el.clientHeight === height.current) pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight <= END;
  };

  useImperativeHandle(ref, () => ({
    jumpTo: (id) => {
      const index = messages.findIndex((m) => m.id === id);
      if (index < 0) return false;
      scroll((o) => list.scrollToIndex(index, { align: "center", ...o }));
      return true;
    },
    toLatest: toEnd,
  }), [list, messages, scroll, toEnd]);

  const items = list.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const atEnd = list.isAtEnd();
  // Near the top, ask for older rows. A page that does not fill the box asks again after each page.
  const short = list.getTotalSize() <= (list.scrollRect?.height ?? 0) ? messages[0]?.id : undefined;
  useEffect(() => { if (still && hasOlder && first < 10) loadOlder?.(); }, [still, first, short, hasOlder, loadOlder]);
  useEffect(() => onAtEnd?.(atEnd), [atEnd, onAtEnd]);

  return (
    <div ref={scroller} onScroll={onScroll} className="h-full overflow-y-auto overflow-x-hidden" role="log" aria-label="Messages" tabIndex={0}>
      <div className="relative w-full" style={{ height: list.getTotalSize() }}>
        {items.map((item) => (
          <div key={item.key} ref={list.measureElement} data-index={item.index} data-id={messages[item.index]!.id}
            className="absolute inset-x-0 top-0" style={{ transform: `translateY(${item.start}px)` }}>
            {row(messages[item.index]!)}
          </div>
        ))}
      </div>
    </div>
  );
}
```

Proven with 10,000 rows of 1 to 260 words, in Chromium and WebKit, at 1440 and 390 px:

| Behaviour | Measured |
|---|---|
| Opens at the end | 1 px or less from it, under 60 rows in the page |
| Stays at the end when messages arrive (one long, or 20 one after the other), the last one grows, the box shrinks by 200 px, the window gets narrower | 1 px or less |
| Leaves a reader who scrolled up alone | the first visible row moves 1 px or less |
| Keeps the place when 250 rows are added on top, and while the wheel keeps turning | 1 px or less; never jumps back |
| Jumps to any loaded row | middle of the row within 2 px of the middle of the box |

What it took:

- It does not follow when its box gets smaller. The `ResizeObserver` with `pinned` does.
- `isAtEnd()` is true before the first row is drawn, and old inside React's `onScroll`. Read the element there.
- A jump aims at an index. Rows added on top while it runs make it load page after page. `still` holds loading back.
- `scrollToIndex` needs the row to be loaded. For a message that is not, load the page around it first.

**What the app's own list does more.** It is this one with the parts below, built in M1-06 and tested in `e2e/messages.spec.ts`:

| What | How |
|---|---|
| Opens at a linked message | the prop `start`: `"end"`, or the id of a loaded message, which is then in the middle. Another run of messages gets another `key`, so that it opens anew |
| Nothing changes above the reader when older pages come | whether a message joins the one before it, or starts a day, is known once that one is loaded. While there are older ones the first loaded message is not shown |
| The start of the conversation | the first row, with the key `start`, once there is no older message |
| Reads downward after a jump | `hasNewer` and `loadNewer`, the mirror of the older ones. Both load by distance, 400 px, and ask the virtualizer for it: in Safari the element is behind while a wheel turns |
| New messages while newer pages are missing | `followOnAppend` only when `hasNewer` is false, and was so before this render: the page with the newest message comes to a reader who may be at the end of what was loaded, and must not take them past 50 messages. They wait in `Page.beyond`, which is what "3 new messages" counts |
| New messages above my own that is on its way | mine stays the last row, and `followOnAppend` looks only at the key of the last one. So the list goes to the end itself when rows come in between and the reader was there |
| Writing while newer pages are missing | The newest messages come in place of the old ones: `View.wrote` makes `newer` another load, and `useLoad` aborts the one that was on its way. Without that its 50 messages come in between and push one's own off the screen |
| Something above the messages in the middle of what they leave free | `middle`. CSS places it, and the virtualizer measures only what it needs: a row whose height follows the others is a `ResizeObserver` loop, which WebKit reports as an error |
| Moves between messages with the keyboard | the index of the focused message goes into `rangeExtractor`, so its row stays in the page. One message has `tabIndex` 0: the focused one, or the lowest on the screen |
| A list shorter than its box | `mt-auto` on the inner box. The offsets stay right, because such a list does not scroll |
| Open at the unread line | `start` with `lead`: `scrollPaddingStart` is a quarter of the box until `scrollToIndex` has settled. Then the heights are known, and when all from the line on fits it goes to the end. `message.list` gives 100 around the mark: 25 after it do not fill a screen |

**To build in M2:**

| What | How |
|---|---|
| Back from a thread on a phone | the first visible message and its offset are kept while the list is gone, and used as `start` |

## Types and calls

```sh
npx --yes openapi-typescript@7.13.0 ../../../docs/openapi.json --default-non-nullable=false -o src/api/schema.gen.ts
```

It cannot be a dependency beside TypeScript 7: npm refuses (`ERESOLVE`), and forced it crashes
(`Cannot read properties of undefined (reading 'createKeywordTypeNode')`). `npx` gives it its own TypeScript 5.

`api/client.ts`. The shorter one in the [Rust note](rust-stack.md#openapi-and-the-web-apps-types) only proved the types;
use this one. `just gen` runs the command.

```ts
import type { components, operations } from "./schema.gen";

export type Op = keyof operations;
export type Input<O extends Op> = operations[O]["requestBody"]["content"]["application/json"];
export type Output<O extends Op> = operations[O]["responses"][200]["content"]["application/json"];
export type Schema<K extends keyof components["schemas"]> = components["schemas"][K];

export class ApiError extends Error {
  readonly status: number;
  /** The server's code, or "network" when no answer of the server came back. */
  readonly code: Schema<"ApiError">["code"] | "network";
  readonly field: string | null;
  readonly retryAfter: number | null;
  constructor(status: number, error?: Schema<"ApiError">) {
    super(error?.message ?? "The server did not answer.");
    this.status = status;
    this.code = error?.code ?? "network";
    this.field = error?.field ?? null;
    this.retryAfter = error?.retry_after ?? null;
  }
}

export async function call<O extends Op>(op: O, input: Input<O>, signal?: AbortSignal): Promise<Output<O>> {
  const res = await fetch(pathOf(op, base()), { // behind `/<workspace>`, but for what belongs to the server
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(input),
    signal: signal ?? null,
  }).catch((e: unknown) => { throw signal?.aborted ? e : new ApiError(0); });
  const body: unknown = await res.json().catch(() => null);
  if (!res.ok || body === null) throw new ApiError(res.status, (body as Schema<"ErrorBody"> | null)?.error);
  return body as Output<O>;
}
```

Types that fail when they should. This file is only checked by `tsc`:

```ts
// Checked by tsc, never run: the types follow the operation name.
import { call } from "./client";

export async function proof() {
  const sent = await call("message.send", { channel: "general", text: "hi" });
  sent.id satisfies number;
  await call("server.info", {});
  // @ts-expect-error channel is missing
  await call("message.send", { text: "hi" });
  // @ts-expect-error text is a string
  await call("message.send", { channel: 1, text: 7 });
  // @ts-expect-error no such field
  await call("message.send", { channel: 1, text: "hi", colour: "red" });
  // @ts-expect-error no such operation
  await call("message.sent", {});
  // @ts-expect-error a message has no title
  sent.title;
}
```

## Events and the cache

`api/events.ts`. The socket, by the client's rules in [contract, section 5](../design/contract.md#5-events-and-the-stream):

```ts
export type Event = Schema<"Event">;

const SILENCE = 35_000; // the server sends a ping every 15 s
const SETTLED = 30_000;

/** 1, 2, 4, 8, 16, then 30 s, each times a random 0.5 to 1 so clients do not return together. */
export const backoff = (tries: number, random = Math.random) => Math.min(30_000, 1000 * 2 ** tries) * (0.5 + random() / 2);

type Handlers = {
  event: (event: Event) => void;
  /** Up to date, and on this version of the server. Every ping. */
  live: (version: string) => void;
  /** Not connected; the next try is at this time. */
  lost: (retryAt: number) => void;
  /** Call client.boot, then connect again. */
  reset: () => void;
  signedOut: (reason: string) => void;
  /** This browser has somebody else by now. */
  others: () => void;
};

/** Opens the event stream after `since` and keeps it open, until `stop`. `now` does not wait for the next try ("Try now"). */
export function connect(since: number, on: Handlers) {
  let seq = since, tries = 0, openedAt = Infinity, heardAt = 0;
  let over = false, socket: WebSocket | undefined, retry: ReturnType<typeof setTimeout> | undefined, silence: ReturnType<typeof setTimeout> | undefined;

  const drop = () => {
    clearTimeout(retry);
    clearTimeout(silence);
    const old = socket;
    socket = undefined; // its handlers stop here: a late close must not open a second connection
    old?.close();
  };
  const heard = () => {
    heardAt = Date.now();
    clearTimeout(silence);
    silence = setTimeout(lost, SILENCE);
  };
  const lost = (wait?: number) => {
    if (Date.now() - openedAt > SETTLED) tries = 0;
    openedAt = Infinity;
    drop();
    const delay = wait ?? backoff(tries++);
    on.lost(Date.now() + delay);
    retry = setTimeout(open, delay);
  };
  const open = () => {
    if (over) return;
    if (isOthers()) { stop(); return on.others(); } // the server would take this connection, as one of theirs
    drop();
    const ws = (socket = new WebSocket(`${base()}/api/v1/events?since=${seq}`));
    heard(); // a connection that never opens is lost after the same time
    ws.onopen = () => { if (ws === socket) openedAt = Date.now(); };
    ws.onmessage = (message) => {
      if (ws !== socket) return;
      heard();
      const event = JSON.parse(message.data as string) as Event;
      if (event.type === "reset") return restart();
      if (event.type === "ping") on.live(event.data.version);
      else if (event.seq == null || event.seq > seq) on.event(event); // else: applied before
      seq = Math.max(seq, event.seq ?? 0);
    };
    ws.onclose = ({ code, reason }) => {
      if (ws !== socket) return;
      if (code === 4401) { stop(); on.signedOut(reason); }
      else if (code === 4400 || reason === "reset") restart();
      else lost(code === 4429 ? 30_000 : undefined);
    };
  };
  const restart = () => { stop(); on.reset(); };

  const now = () => { tries = 0; open(); };
  const offline = () => lost();
  const shown = () => { if (!document.hidden && (!socket || Date.now() - heardAt > SILENCE)) now(); };
  window.addEventListener("online", now); // the old connection may be on the old network
  window.addEventListener("offline", offline);
  document.addEventListener("visibilitychange", shown);
  const stop = () => {
    over = true;
    drop();
    window.removeEventListener("online", now);
    window.removeEventListener("offline", offline);
    document.removeEventListener("visibilitychange", shown);
  };
  open();
  return { stop, now };
}
```

`app/boot.ts` calls it, and `app/connection.ts` makes the bars of [ui.md, 5.14](../design/ui.md#514-when-something-is-wrong) from `lost` and
`live`. The bars wait on timers and not on the clock, so `page.clock.runFor` moves them in a test.

Queries have `networkMode: "always"`. With TanStack's own setting a query without a network waits, and shows a skeleton for as long as that
takes; now it fails and says so. When the stream is back `readFailed` reads what failed.

The cache. A list is one plain `useQuery` that holds one run of messages:

```ts
export type Message = Schema<"Message">;
/** One run of messages, oldest first: a channel (thread is null), or the replies of a thread. */
export type Page = Schema<"MessagePage">;
export const listKey = (channel: number, thread: number | null = null) => ["message.list", channel, thread] as const;
type Key = ReturnType<typeof listKey>;

const shown = (m: Message) => m.deleted_at === null || m.reply_count > 0;

/** Makes the page hold this message: in place of the one with its id, or of the pending one with its nonce. */
export function put(page: Page, message: Message): Page {
  const same = (m: Message) => m.id === message.id || (m.nonce !== null && m.nonce === message.nonce && m.user_id === message.user_id);
  const rest = page.items.filter((m) => !same(m));
  const known = rest.length < page.items.length;
  const first = page.items[0], last = page.items.at(-1);
  // A message outside what is loaded arrives when the reader scrolls there.
  if (!known && ((page.has_older && first && message.id < first.id) || (page.has_newer && last && message.id > last.id))) return page;
  if (!shown(message)) return known ? { ...page, items: rest } : page;
  // By id, not at the end: the answer to my own message can overtake somebody else's event.
  const at = rest.findLastIndex((m) => m.id < message.id) + 1;
  return { ...page, items: rest.toSpliced(at, 0, message) };
}

/** One event on one page. Pure, and the same event twice changes nothing the second time. */
export function patchPage(page: Page, thread: number | null, event: Event): Page {
  if (event.type !== "message.created" && event.type !== "message.updated" && event.type !== "message.deleted") return page;
  const { message, thread: state } = event.data;
  if (message.thread_id === thread) page = put(page, message);
  if (message.id === thread) page = { ...page, root: message };
  if (!state) return page;
  const count = (m: Message) => (m.id === state.id ? { ...m, ...state } : m);
  return { ...page, items: page.items.map(count).filter(shown), root: page.root && count(page.root) };
}

// The last events. A page that the server read before an event can arrive after it.
const recent: Event[] = [];

/** Every change of server data in the cache goes through here. */
export function applyEvent(qc: QueryClient, event: Event) {
  recent.push(event);
  if (recent.length > 1000) recent.shift();
  switch (event.type) {
    case "message.created":
    case "message.updated":
    case "message.deleted":
      for (const [key] of qc.getQueriesData<Page>({ queryKey: ["message.list", event.data.message.channel_id] }))
        qc.setQueryData<Page>(key, (page) => page && patchPage(page, (key as unknown as Key)[2], event));
  }
}

/** Reads a page, and lays the events on it that came in while it was on its way. */
export async function readPage([, channel, thread]: Key, where: { before?: number; after?: number; around?: number } = {}, signal?: AbortSignal): Promise<Page> {
  const last = recent.at(-1);
  let page = await call("message.list", { channel, thread, limit: 50, ...where }, signal);
  for (const event of recent.slice(last ? recent.indexOf(last) + 1 : 0))
    if ("message" in event.data && event.data.message.channel_id === channel) page = patchPage(page, thread, event);
  return page;
}

/** Puts the page before the first message on top of what is cached when it arrives, not when it was asked for. */
export async function loadOlder(qc: QueryClient, key: Key) {
  const first = qc.getQueryData<Page>(key)?.items[0];
  if (!first) return;
  const older = await readPage(key, { before: first.id });
  const before = older.items.filter((m) => m.id < first.id);
  qc.setQueryData<Page>(key, (page) => page && (page.items[0]?.id === first.id ? { ...page, items: [...before, ...page.items], has_older: older.has_older } : page));
}

let sent = 0;

/** Shows the message at once, then puts the server's answer in its place. The event does the same, in either order. */
export async function send(qc: QueryClient, me: number, channel: number, thread: number | null, text: string) {
  const key = listKey(channel, thread), nonce = crypto.randomUUID(), at = Date.now();
  const show = (m: Message) => qc.setQueryData<Page>(key, (page) => page && put(page, m));
  show({
    id: Number.MAX_SAFE_INTEGER - 1e6 + ++sent, // after every real message, in the order sent
    channel_id: channel, user_id: me, text, thread_id: thread, nonce, created_at: at, edited_at: null, deleted_at: null,
    reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], named_user_ids: [], for_user_ids: [],
  });
  show(await call("message.send", { channel, thread, text, nonce }));
}
```

`app/boot.ts`, called once above every screen that reads:

```ts
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { call } from "@/api/client";
import { applyEvent, connect } from "@/api/events";

/** client.boot, then the stream from its seq. Called once, above every screen that reads. */
export function useBoot(onSignedOut: (reason: string) => void) {
  const qc = useQueryClient();
  const [retryAt, setRetryAt] = useState<number | null>(); // null: up to date; undefined: the first connection
  const [version, setVersion] = useState<string>();
  const loaded = useRef<string>(undefined); // the version of the first boot: the one this page's code is from
  const stream = useRef<ReturnType<typeof connect>>(undefined);
  const boot = useQuery({ queryKey: ["client.boot"], queryFn: ({ signal }) => call("client.boot", {}, signal), staleTime: Infinity });
  const { data, dataUpdatedAt } = boot;
  useEffect(() => {
    if (!data) return;
    loaded.current ??= data.version;
    const s = (stream.current = connect(data.seq, {
      event: (event) => applyEvent(qc, event),
      live: (v) => { setRetryAt(null); setVersion(v); },
      lost: setRetryAt,
      signedOut: onSignedOut,
      // Boot first, the lists after it: a list read before boot's seq can miss a message for good.
      reset: () => void qc.refetchQueries({ queryKey: ["client.boot"] }).then(() => readAgain(qc, { predicate: (q) => q.queryKey[0] !== "client.boot" })),
    }));
    return s.stop;
  }, [qc, data, dataUpdatedAt, onSignedOut]);
  return { boot: data, retryAt, tryNow: () => stream.current?.now(), outdated: !!version && version !== loaded.current };
}
```

A list:

```tsx
const { data } = useQuery({
  queryKey: key,                                       // listKey(channel) or listKey(channel, thread)
  queryFn: ({ signal }) => readPage(key, {}, signal),
  enabled: !!boot,                                     // never before boot has answered
  staleTime: Infinity,                                 // events keep it fresh
});
```

`new QueryClient({ defaultOptions: { queries: { retry: 1, refetchOnWindowFocus: false } } })`.

Seven ways to lose or misplace a message. A test covers each. The ones marked * were also seen to go wrong without
the rule:

| What happens | Rule |
|---|---|
| A list is read before `client.boot`. A message written between the two is in neither the list nor the stream | * `enabled: !!boot`; after a reset, boot first and then the rest |
| The server reads a page, an event overtakes the answer | `readPage` lays the events that came in meanwhile on the page |
| A list is on its way for the first time when it has to be read again. `invalidateQueries` cancels a running read only when the query has data, and else keeps its old answer | * `readAgain`: `cancelQueries`, then `invalidateQueries` |
| More of a list is on its way, by `loadNewer` or a jump, when one joins the channel or after a reset. That is no query, so `readAgain` does not know of it | * `readPage` reads once more when such an event came in meanwhile |
| `useInfiniteQuery.fetchNextPage` writes back the pages it started with, so an event during the load is gone | * no infinite query; `loadOlder` adds to what is cached at the end |
| My answer (id 10) overtakes someone's event (id 9) | `put` sorts by id |
| A dead connection stays "open": no `close`, no error | * 35 s without a frame; `online` and `offline` |

- The pending message has the row key of the real one (`user_id/nonce`), so the row is kept when the answer comes.
- Only `message.*` is patched here. Every other type is one more `case` in `applyEvent`.
- Events patch the answer of `client.boot` too, so its `data` changes with every one. The effect in `app/boot.ts` must not depend
  on it, or each event opens a new connection. The app's own reads `seq` once and connects again only after a `reset`, also when
  that `client.boot` failed: the server then says `reset` again.
- The app's own is in `api/messages.ts`. A thread has a list of its own, and an event goes to every list that has its message. `loadNewer` puts the pages after the last
  message under it, and with the last of them what events have told of meanwhile. `lookAgain` reads on after the last message where events can
  have told of too little: in a channel that one only looks at, and when one joins it. Whatever is on its way then is read once more.
- `send` above has no failure path. The app's own is in `api/unsent.ts`: what the server has not taken is a list of its own, `["unsent"]`, and in
  `localStorage`, so no page of messages ever has a pending row. The list shows it after the page. It goes when the answer or the event has its
  nonce, or when a page that is read has it.

## Markdown

`lib/markdown.tsx`:

```tsx
import { nameToEmoji } from "gemoji";
import { memo, type ComponentProps, type ReactNode } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { Icon } from "@/components/ui/icon";
import { remarkMentions } from "./mentions";

type SpanProps = ComponentProps<"span"> & { "data-token"?: string; "data-value"?: string };

const link = (href: string | undefined, children: ReactNode) =>
  href ? <a href={href} target="_blank" rel="noopener noreferrer">{children}</a> : <>{children}</>;

const components: Components = {
  a: ({ href, children }) => link(href, children),
  // Pictures in the text would make every reader's browser call a stranger's server.
  img: ({ src, alt }) => link(typeof src === "string" ? src : undefined, alt || src),
  // The box of a task shows how it stands, where another list has its dot. It is no control.
  input: ({ checked }) => (
    <span role="img" aria-label={checked ? "Done" : "To do"} className="float-start -ms-5 me-1.5 mt-[calc((1lh-14px)/2)] grid size-3.5 place-items-center rounded-sm border border-control">
      {checked && <Icon name="check" className="size-3" />}
    </span>
  ),
  span: ({ node: _node, ...props }) => {
    const { "data-token": kind, "data-value": value = "", children } = props as SpanProps;
    if (kind === "mention") return <span className="rounded-sm bg-brand-soft px-1 font-medium text-link" data-token={kind}>{children}</span>;
    if (kind === "channel") return <a data-token={kind} href={`/c/${value}`}>{children}</a>;
    if (kind === "emoji") return Object.hasOwn(nameToEmoji, value) ? <span role="img" aria-label={value} data-token={kind}>{nameToEmoji[value]}</span> : <>{children}</>;
    return <span>{children}</span>;
  },
};

/** Anything but a web or mail address is not a link. Relative ones too: "[x](/setup)" is text. */
const urlTransform = (url: string) => (/^(https?:\/\/|mailto:)/i.test(url) ? url : "");

// The parser calls itself for each level: 4,000 "> " in a row end the stack, 8,000 characters of "+ " take
// 1.2 s first. Nobody writes 30 levels.
const TOO_DEEP = /(?:(?:>|[-+*][ \t]|\d+[.)][ \t])[ \t]*){30}|[*_~]{100}/;

function render(text: string): ReactNode {
  if (!TOO_DEEP.test(text)) {
    try {
      return Markdown({ remarkPlugins: [remarkGfm, remarkMentions], components, urlTransform, children: text });
    } catch { /* still too deep: one message must not take the conversation down */ }
  }
  return <p className="whitespace-pre-wrap">{text}</p>;
}

/** Message text. No rehype-raw: HTML in the source is shown as the letters it is. */
export const MessageText = memo(function MessageText({ text }: { text: string }) {
  return <div className="message-text" dir="auto">{render(text)}</div>;
});
```

`lib/mentions.ts`:

```ts
import type { Nodes, Parents, PhrasingContent, Root } from "mdast";

// @ada, #general and :tada: inside text. Not inside code or links: those are other node types.
const TOKEN = /(?<![\p{L}\p{N}_@/.\\-])@([A-Za-z0-9._-]*[A-Za-z0-9])|(?<![\p{L}\p{N}_/@#:])(?:#([\p{Ll}\p{Lo}\p{N}_-]+)|:([a-z0-9_+-]+):)|\n/gu;

const token = (kind: string, value: string, source: string): PhrasingContent => ({
  type: "emphasis", // any phrasing parent; hName decides the element
  data: { hName: "span", hProperties: { "data-token": kind, "data-value": value } },
  children: [{ type: "text", value: source }],
});

function split(text: string): PhrasingContent[] {
  const out: PhrasingContent[] = [];
  let at = 0;
  for (const m of text.matchAll(TOKEN)) {
    if (m.index > at) out.push({ type: "text", value: text.slice(at, m.index) });
    if (m[0] === "\n") out.push({ type: "break" });
    else if (m[1]) out.push(token("mention", m[1], m[0]));
    else if (m[2]) out.push(token("channel", m[2], m[0]));
    else out.push(token("emoji", m[3]!, m[0]));
    at = m.index + m[0].length;
  }
  if (at < text.length) out.push({ type: "text", value: text.slice(at) });
  return out;
}

function walk(node: Nodes) {
  if (!("children" in node) || node.type === "link" || node.type === "linkReference") return;
  const parent = node as Parents;
  parent.children = parent.children.flatMap((child): Parents["children"] => {
    if (child.type === "text") return split(child.value);
    walk(child);
    return [child];
  }) as typeof parent.children;
}

/** A remark plugin: turns mentions, channels, emoji and single line breaks into nodes. */
export function remarkMentions() {
  return (tree: Root) => walk(tree);
}
```

- There is no `rehype-raw` and there must never be. `<script>`, `<img onerror>`, `<svg onload>` and `<iframe srcdoc>` came
  out as text: no such element, no `on…` attribute, no request to another server, nothing ran.
- **A message can crash the page.** 8,000 characters is the longest message; so many `> `, `+ `, `1. ` or `**` end the
  parser's stack (`RangeError`), some after 1.2 s. `TOO_DEEP` and the `catch` show such text as it is. The slowest of 27
  hostile messages then takes about 140 ms.
- `Markdown(…)` is called as a function so that `catch` sees its errors. It uses no hooks in version 10.
- The `@` part of `TOKEN` follows [the contract's rules](../design/contract.md#mentions-in-text). The server decides: here every
  `@name` and `#name` is marked, and moot makes a chip only for an id in `Message.mentions` and a link only for a channel that exists.
  Look the name up in the component and return `<>{children}</>` for the rest, as `:emoji:` does.
- `gemoji`: import `nameToEmoji` alone (15 kB gzip). The full list with search words makes it 45 kB.
  The picker needs that list. `lib/emoji` imports it as `gemoji?whole`, so that it is a module of its own and stays out of the first screen.
- Tailwind takes the looks from lists, headings and links. `.message-text` in `index.css` gives them back; copy it from
  here and set the sizes from the UI page.

```css
.message-text {
  overflow-wrap: anywhere;
  > * + * { margin-top: 0.25rem; }
  ul { list-style: disc; padding-left: 1.25rem; }
  ol { list-style: decimal; padding-left: 1.5rem; }
  h1, h2, h3, h4, h5, h6 { font-weight: 600; }
  a { color: var(--link); text-decoration: underline; text-underline-offset: 2px; }
  code { font-family: var(--font-mono); font-size: var(--text-code); background: var(--code); border-radius: 4px; padding: 0.1em 0.3em; }
  pre { overflow-x: auto; background: var(--code); border: 1px solid var(--border); border-radius: 6px; padding: 0.5rem 0.75rem; }
  pre code { background: none; padding: 0; }
  blockquote { border-left: 3px solid var(--border-strong); padding-left: 0.75rem; color: var(--text-dim); }
  table { display: block; overflow-x: auto; border-collapse: collapse; }
  th, td { border: 1px solid var(--border); padding: 0.25rem 0.5rem; }
}
```

The app's own differs in this. Text that Markdown would drop is shown as it was typed: HTML, definitions, footnotes, and a link to anything
but http, https and mailto. The parser for these is switched off, so a hostile string stays one text. A heading is a bold line, and an address on
this server opens in place. Some hundred marks that stand close together and never end can hold the page for half a second, so such a text is not
parsed at all (`TOO_DEEP`). The same goes for a hundred marks in a row that could end an address, and for many "www." after a "_": for each the parser
reads on to the end. `lib/mentions.ts` splits only what the walk of `lib/markdown.tsx` has left as text, and two contexts say who and what a name leads to: one
for the conversation, one for the message.

The completions of the composer are no `Autocomplete` of Base UI: its input makes the field a `combobox`, which a box of several lines cannot be, and takes
its Enter and its arrows also when nothing is offered. `components/ui/completions.tsx` is a `listbox` that the textarea names with `aria-activedescendant`.
An effect must not return what `scrollIntoView` does: in newer browsers that is a promise, and React calls it as the clean-up.

## Installable app and push

`public/manifest.webmanifest`. No Vite plugin.

The manifest is for the server, which is one app. The worker is registered once per workspace, with
`register("/sw.js", { scope: "/harbour-bikes/" })`: a scope below the script's own folder is allowed, and each registration has its
own subscription.

```json
{
  "name": "moot",
  "short_name": "moot",
  "description": "Team chat you host yourself",
  "id": "/",
  "start_url": "/",
  "scope": "/",
  "display": "standalone",
  "background_color": "#f6f6f8",
  "theme_color": "#f6f6f8",
  "icons": [
    { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
    { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png" },
    { "src": "/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" }
  ]
}
```

[`public/sw.js`](../../crates/moot-web/ui/public/sw.js) is the worker, served with `Cache-Control: no-cache`: pushes only, no fetch
handler and no cache. [`app/push.ts`](../../crates/moot-web/ui/src/app/push.ts) is the page's side. What M4-04 found:

- **Not `navigator.serviceWorker.ready`.** It waits for a worker of the address that the page was loaded at. The home page on a phone
  is `/harbour-bikes`, which is outside the scope `/harbour-bikes/`, so there it waits without end, also after the router has gone on.
  What `register()` gives is the right one; before `subscribe` it has to be `activated`.
- For the same reason the worker finds a window with `includeUncontrolled: true` and the path, and not by what it controls.
- `requestPermission()` comes first in the press, before anything is waited for: Safari and Firefox refuse it later.
- `subscribe` with another key than that of the subscription which is there fails. The old one goes first.
- moot remembers `on` or `off` per account and workspace (`lib/kept.ts`), so the switch is right at once. Each load of the page tells
  the server the subscription again when it is on: the server forgets it with the session.
- Each page that knows who is signed in, one of the server too, looks at the subscriptions of every workspace (`getRegistrations()`).
  One that this account did not turn on goes: somebody else had it and did not sign out, and the server would go on sending to it.
- One change at a time, over all tabs, with `navigator.locks`.

Proven in full Chromium: the manifest has no errors, the page is
installable (a window of Playwright's is like a private one, and `in-incognito` is all that `Page.getInstallabilityErrors` says), a push sent through the browser's
debugging protocol shows the right notification, and a click event closes it, focuses the page and hands it the URL.
A push from a real push service and a real click are [not checked](#not-checked).

## Playwright

The options were run. The project list was checked with `--list` on empty files: each file lands in the project that
[testing, section 4.1](../design/testing.md#41-how-they-run) names. Each test starts its own `moot`, so there is no `webServer`.

```ts
const chromium = { channel: "chromium" } as const; // the headless shell refuses notifications
const ignore = ["**/shots/**", "**/speed.spec.ts"];
export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  fullyParallel: true,
  workers: 4,
  timeout: 30_000,
  reporter: [["list"]],
  projects: [
    { name: "chromium", testIgnore: ignore, use: chromium },
    { name: "webkit", testIgnore: ignore, grep: /@webkit/, use: { browserName: "webkit" } },
    { name: "shots", testDir: "e2e/shots", testIgnore: "site.spec.ts", use: chromium },
    { name: "speed", testMatch: "speed.spec.ts", workers: 1, use: chromium },
    { name: "site", testMatch: "shots/site.spec.ts", use: chromium },
  ],
  use: { trace: "retain-on-failure", serviceWorkers: "block", contextOptions: { reducedMotion: "reduce" } },
});
```

```sh
npx playwright install chromium webkit
```

- `channel: "chromium"` is the full browser. The headless shell refuses notifications.
- On macOS the full browser took 6 to 19 s to close after `browser.close()`, the headless shell 40 ms. The overview sheets use
  the shell. The runs of the tests did not get longer by it.
- Two pictures of one page at 2× differed by a shade at round corners in about one run of three. With
  `--disable-gpu-rasterization` 32 of 32 were the same, byte for byte.
- WebKit on Linux has no passkeys, but `PublicKeyCredential` is there: Playwright 1.66.1 puts a class in its place, before the init
  scripts of the tests and without `parseCreationOptionsFromJSON` (`_publicKeyCredentialScript` in its `coreBundle.js`). So `??=` does
  nothing, and the tests replace the whole of it (`likeSafari` in `e2e/person.ts`).
- WebKit writes `Unhandled Promise Rejection: ` before the error of a promise that nobody caught. Chromium does not.
- Without a viewport `<meta>` a page is 980 px wide on a phone with `isMobile`. A sample page needs it too.
- `getBoundingClientRect()` of an SVG path leaves out its stroke: a dot drawn as `h.01` measures 0 × 0, a line has no height.
- With `serviceWorkers: "block"` the browser logs the warning `Service Worker registration blocked by Playwright` on
  every page. A "no console output" check must allow exactly that text. The push test asks for
  `browser.newContext({ serviceWorkers: "allow" })`.
- The permission starts as `default`, and `requestPermission()` answers `denied` at once. `grantPermissions(["notifications"])` on
  the context allows it, also for a page that is open. `e2e/push.ts` has the browser maker's push service, and gives the worker a push.
- With `serviceWorkers: "block"`, `register()` gives nothing: `undefined`, and no error.
- Do not poll `getNotifications()` right after a push: Chromium then lost the notification in 9 of 20 runs. Wrap
  `registration.showNotification` in the worker and wait for it; 28 of 28 runs were right.
- Without "block", WebKit sends a page's requests through the worker, and `page.route` does not see them.
- For the 35 s rule use `page.clock.install()` and `page.clock.runFor(…)`; the WebSocket keeps working under it.
- WebKit logs a CSP refusal for the style that `screenshot()` itself adds. Look at the console before the picture.
- axe in WebKit reports Base UI's focus guards (`aria-command-name`). Run axe in Chromium only.

A screen in both sizes and themes, with axe, the scan and the console:

```ts
test(state, async ({ page }) => {
  const problems: string[] = [];
  page.on("console", (m) => { if ((m.type() === "error" || m.type() === "warning") && m.text() !== BLOCKED) problems.push(m.text()); });
  page.on("pageerror", (e) => problems.push(String(e)));
  await page.goto(path);
  await page.locator("h1").first().waitFor();
  await page.evaluate(() => document.fonts.ready);
  await open?.(page);
  const found = await uxScan(page);
  await page.screenshot({ path: `${shots}/${state}--${size}-${scheme}.png` });
  const axe = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"]).analyze();
  expect.soft(axe.violations.flatMap((v) => v.nodes.map((n) => `${v.id}: ${n.html.slice(0, 120)} ${n.failureSummary?.split("\n")[1]}`))).toEqual([]);
  expect.soft(report(found)).toBe("nothing found");
  expect.soft(problems).toEqual([]);
});
```

`shots` is the folder at the root of the repository: `path.resolve(import.meta.dirname, "../../../../../target/shots")` from a file in
`e2e/shots/`. Both sizes and schemes come from `test.use({ viewport, colorScheme: scheme, isMobile, hasTouch })` in a loop over
1440×900 and 390×844. 36 pictures take 8 s with 4 workers.

The UX scan runs in the page. Its hard part is asking what a finger or the mouse would really hit:

```ts
const related = (a: Element, b: Element) => a.contains(b) || b.contains(a);
// The part of an element that its scrolling and clipping parents let through.
const clip = (el: Element) => {
  let { left, top, right, bottom } = el.getBoundingClientRect();
  let fixed = getComputedStyle(el).position === "fixed";
  for (let e = el.parentElement; e && !fixed; e = e.parentElement) {
    const s = getComputedStyle(e);
    if (s.overflowX !== "visible" || s.overflowY !== "visible") {
      const r = e.getBoundingClientRect();
      left = Math.max(left, r.left); top = Math.max(top, r.top); right = Math.min(right, r.right); bottom = Math.min(bottom, r.bottom);
    }
    fixed = s.position === "fixed";
  }
  left = Math.max(left, 0); top = Math.max(top, 0); right = Math.min(right, vw); bottom = Math.min(bottom, vh);
  return { left, top, right, bottom, width: right - left, height: bottom - top };
};
const hits = (el: Element, x: number, y: number) => {
  const hit = document.elementFromPoint(x, y);
  return !!hit && (related(el, hit) || !!el.closest("label")?.contains(hit));
};
// … controls: every shown button, field, link, tab and menu item
// Under a dialog on purpose: its middle is not reachable.
const onTop = controls.filter((el) => { const r = clip(el); return hits(el, r.left + r.width / 2, r.top + r.height / 2); });

// A menu, dialog, popover or tooltip may lie over the page; anything else (a toast, a banner) may not.
const POPUP = "[role=dialog], [role=alertdialog], [role=menu], [role=listbox], [role=tooltip], [data-slot=tooltip-content]";
const underPopup = (el: Element, x: number, y: number) => {
  const popup = document.elementFromPoint(x, y)?.closest(POPUP);
  return !!popup && !popup.contains(el);
};
// … the other checks
if (phone) for (const el of onTop) {
  if (el.matches("a") && getComputedStyle(el).display === "inline") continue; // a link in running text
  const r = clip(el), x = r.left + r.width / 2, y = r.top + r.height / 2, reach = 21;
  // Measures what a finger hits, so a larger ::before (tap-44) or a wrapping label counts.
  const touches = (px: number, py: number) => { const hit = document.elementFromPoint(px, py); return !!hit && (el.contains(hit) || !!el.closest("label")?.contains(hit) || underPopup(el, px, py)); };
  const b = el.getBoundingClientRect();
  const tall = b.height >= 44 || (touches(x, y - reach) && touches(x, y + reach));
  const broad = b.width >= 44 || (touches(x - reach, y) && touches(x + reach, y));
  if (!tall || !broad) out.push({ check: "tap", what: name(el), detail: `${Math.round(b.width)}×${Math.round(b.height)} px, a finger needs 44×44` });
}
```

- A broken page with one fault per check must be found, and every good screen must give "nothing found". It found all
  six kinds it had: `covered`, `overlap`, `cut`, `unnamed`, and two that testing.md now calls `sideways` (here `wide`) and `target`
  (here `tap`). The [other checks](../design/testing.md#7-the-ux-scan) are not written.
- Wait for the `h1` first. A page that has not drawn yet passes every check.
- `related()` is too kind for the 44 px check: a hit on a parent counts. Use `el.contains(hit)` there.
- Under an open menu or dialog, controls are covered on purpose. `underPopup` leaves those out.

The page with all pictures. It ran as a `globalTeardown`; testing.md adds the findings and the overview sheets:

```ts
import { readdir, writeFile } from "node:fs/promises";
import path from "node:path";

/** Runs after the last test: one page with every screenshot, a row per screen. */
export default async function contactSheet() {
  const dir = path.resolve(import.meta.dirname, "../../../../../target/shots");
  const files = (await readdir(dir).catch(() => [])).filter((f) => f.endsWith(".png")).sort();
  if (!files.length) return;
  const screens = Map.groupBy(files, (f) => f.split("--")[0]!);
  const rows = [...screens].map(([screen, shots]) => `<h2>${screen}</h2><div>${shots.map((f) => `<a href="${f}"><img src="${f}" loading="lazy" alt="${f}"><span>${f.slice(screen.length + 2, -4)}</span></a>`).join("")}</div>`);
  await writeFile(`${dir}/index.html`, `<!doctype html><meta charset="utf-8"><title>moot: every screen</title><style>
body{font:13px system-ui;margin:24px;background:#888;color:#fff}h2{font-size:15px;margin:24px 0 8px}div{display:flex;flex-wrap:wrap;gap:16px;align-items:start}
a{color:inherit;text-decoration:none}img{display:block;height:360px;border-radius:6px;box-shadow:0 2px 12px #0006}span{display:block;margin-top:4px}</style>${rows.join("\n")}\n`);
}
```

## Numbers

| | |
|---|---:|
| JavaScript, one file with everything above | 843 kB, 259 kB gzip |
| CSS | 56 kB, 9.5 kB gzip |
| Inter, 14 files; English text loads one or two | 464 kB |
| `vite build` | 0.15 s |
| `npm run build` with `tsc` | 1.2 s |
| `npm ci` with a warm cache | 0.9 s, about 185 packages, `npm audit` finds 0 |
| Vitest, 46 tests | 0.7 s |
| Playwright, 101 tests, two browsers, 4 workers | 59 s |

| Library | gzip |
|---|---:|
| react, react-dom | 65.8 kB |
| Base UI, the seven components | 70.1 kB |
| Base UI Autocomplete on top of Dialog | 29.8 kB |
| react-markdown, remark-gfm | 46.5 kB |
| cn with our sizes | 15.1 kB |
| gemoji, names only | 15.1 kB |
| react-router | 12.5 kB |
| TanStack Virtual | 12.1 kB |
| TanStack Query | 9.9 kB |

Each was built on top of React alone; together they share code, so the sum is lower. Vite warns about a file over
500 kB. It is only a warning.

## Not checked

| What | Why it matters |
|---|---|
| A push from a real push service | `pushManager.subscribe` never answered in a headless browser, Chromium or Chrome. Try `subscribe` by hand on a real browser |
| A click on a real notification; `openWindow` when no tab is open | a test can only send the event |
| A phone: Safari's momentum scroll, the keyboard over the composer, the app on the home screen | only desktop WebKit ran. `interactive-widget=resizes-content` is not known to do anything on iOS |
| Firefox | it did not start on this machine |
| Opening a message that is not loaded: `readPage` with `around`, then `jumpTo`; loading newer pages downward | `put` and `readPage` allow for it; no test did it |
| The real moot server | a stand-in server answered, with the contract's shapes |
| Events other than `message.*`; a failed send | not written |
| Close codes 4400 and 4429 | written, not run. The `reset` frame, 4401 and a cut connection ran |
| `cn`'s Vite plugin (`cn/vite`) | its readme says it makes `cn` smaller |
| The maskable icon and the badge on Android | named above; no phone was used |
| Windows, Linux | the pictures and times are from macOS |

Not in v1: offline use, a Radix component, a second state library, code splitting beyond `lazy` pages.
