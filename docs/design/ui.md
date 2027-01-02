# UI

The design of the web app. Build from this page; judge screenshots against it. The spine is
[architecture](../architecture.md); what we do not build is in [vision](../vision.md); the demo team,
the screenshot suite, the scan and the review are in [testing](testing.md).
Where a wireframe and the wording table (section 8) differ, the table wins. In the wireframes ▣ is the
mark, ◍ an avatar, ⌕ search, ⌾ attach, ☺ emoji, ♢ the bell, ▤ reply, ⚇ people, ⚿ a lock, ➤ send.

1 [Principles](#1-principles) · 2 [Tokens](#2-tokens) · 3 [Layout](#3-layout) ·
4 [Components](#4-components) · 5 [Screens](#5-screens-and-dialogs) ·
6 [Conversation](#6-conversation-behaviour) · 7 [Keyboard, accessibility](#7-keyboard-and-accessibility) ·
8 [Wording](#8-wording) · 9 [Identity](#9-identity) · 10 [Screen catalogue](#10-screen-catalogue) ·
11 [Quality bar](#11-the-quality-bar) · 12 [Needs from the contract](#12-what-the-ui-needs-from-the-contract) ·
13 [Not in v1](#13-not-in-v1)

## 1. Principles

- **The messages are the screen.** Everything else is quieter than they are: one accent colour, hairlines, no boxes around boxes.
- **Familiar.** Sidebar, conversation, composer, thread on the right. A thing sits where people look for it first.
- **Nothing jumps.** Space for an image, a chip or a status line is there before the thing is.
- **Always an answer.** Every press shows something within 100 ms. Every failure says what to do next.
- **One look.** Same tokens and components on every screen, both themes, desktop and phone. It copies no other product's colours, icons, wording or visuals.

"Great" means all of this is true:

| Check | Number |
|---|---|
| Your own message is in the list after Enter | under 50 ms |
| A conversation you opened before paints | under 100 ms, no skeleton |
| Layout shift when images, fonts or new data load | 0 px for what you are reading |
| Text contrast, both themes | 4.5:1 or more |
| Focus ring, check box, radio, switch, presence dot, and an icon that is a control's only content, on `--bg` and `--sidebar` | 3:1 or more. The border of a field, select or secondary button is a hairline on purpose and is not measured; its label and text carry it |
| Tap targets on a phone | 44 × 44 px |
| Everything reachable with the keyboard alone | yes |
| The UX scan ([testing](testing.md), section 7) | nothing found |
| Findings from section 11 | no blocker, no major |

## 2. Tokens

All in `ui/src/styles/tokens.css` as CSS custom properties. The base is Helico's house look; changes are
listed at the end of this section.

**How they reach Tailwind.** `@theme` starts with `--color-*: initial; --text-*: initial;
--radius-*: initial; --shadow-*: initial; --breakpoint-*: initial;`, then names what exists. The names are
shadcn/ui's, with our values behind them, so a component that is added needs no renaming:

| Class name | Value | Class name | Value |
|---|---|---|---|
| `background` | `--bg` | `muted-foreground` | `--text-dim` |
| `foreground`, and every other `…-foreground` | `--text` | `destructive` | `--danger` |
| `card`, `popover` | `--surface` | `border` | `--border` |
| `primary`, `primary-hover` | `--accent-fill`, `--accent-fill-hover` | `input` | `--border-strong` |
| `primary-foreground` | `--accent-text` | `ring` | `--accent` |
| `secondary`, `muted`, `accent` | `--hover` | `text-xs`, `text-sm`, `text-base` | `small`, `ui`, `message` (Type, below) |

`accent` is therefore the hover grey, as in every shadcn/ui component. Our blue is `brand` (`--accent`) and
`brand-soft` (`--accent-soft`). `--text-faint` is `faint`. Every other token has its own name: `sidebar`, `code` (only
as `bg-code`: `text-code` is a size), `control`, `pressed`, `row-hover`, `selected`, `link`, `danger-fill`,
`danger-fill-hover`, `danger-soft`, `warn`, `warn-soft`, `ok`, `mark`, `scrim`, `scrim-image`; and the sizes
`text-tag`, `text-code`, `text-title`, `text-hero`. Breakpoints: `sm` and `md` are both 43.75rem (700 px), `lg` is
68.75rem (1100 px).

A class that names no token makes no CSS, and nothing warns. So a unit test reads every `.tsx` and fails on such a
class ([testing](testing.md#3-web-unit-tests)).

### Colour

| Token | Light | Dark | Use |
|---|---|---|---|
| `--bg` | #FFFFFF | #191A1E | conversation, pages |
| `--sidebar` | #F6F6F8 | #141518 | sidebar, settings navigation, phone home |
| `--surface` | #FFFFFF | #232429 | inputs, menus, dialogs, chips |
| `--code` | #F4F4F6 | #232429 | inline code, code blocks, file cards |
| `--border` | #E6E6EA | #2E3036 | hairlines |
| `--border-strong` | #D2D2D8 | #3D4048 | inputs, copy fields, secondary buttons |
| `--control` | #7E818B | #767983 | unchecked box, radio, switch track, away ring (never text) |
| `--text` | #1E1F24 | #E8E9ED | text |
| `--text-dim` | #4D5059 | #B4B7C0 | secondary text, icons in controls, read channels |
| `--text-faint` | #696C77 | #92959F | times, hints, placeholders, section labels |
| `--hover` | #F0F0F3 | #2C2D33 | hover on controls, list rows and menu rows, also on `--surface` |
| `--pressed` | #E3E3E7 | #37383E | a control while it is pressed: `--hover` with 6% `--text` mixed in |
| `--row-hover` | #F7F7F9 | #1F2025 | hover on a message |
| `--accent` | #2F6BE0 | #5B8DF0 | focus ring, unread line, selection, checked control |
| `--accent-fill` | #2F6BE0 | #3A70DD | primary button, count pill, `@me` |
| `--accent-fill-hover` | #2860CC | #3265CE | its hover; active is the same colour |
| `--accent-text` | #FFFFFF | #FFFFFF | text on `--accent-fill`, `--danger-fill` and avatars |
| `--link` | #2A62D0 | #7BA4F5 | links, `@handle`, "4 replies" |
| `--selected` | accent 12% over what is behind | accent 22% | selected row, the highlighted row of a `command-list` or a `combobox`, and text that is selected, which is then in `--text`, a link too; never behind `--link` |
| `--accent-soft` | accent 10% mixed into `--bg` | accent 16% | a message that mentions you, `@handle`, own reaction, notices |
| `--danger` | #C23030 | #F58585 | error text, delete |
| `--danger-fill` | #C93636 | #C93636 | the delete button in a confirmation |
| `--danger-fill-hover` | #B53131 | #B53131 | its hover; active is the same colour |
| `--danger-soft` | #FCEBEB | #3E2325 | error notice |
| `--warn` | #8F6000 | #F0C24A | warning icon and text |
| `--warn-soft` | #FBF3DF | #362D17 | warning notice, connection bar |
| `--ok` | #1B9060 | #4CC993 | active dot, "Copied" tick (never text) |
| `--mark` | #FFE9A8 | #5C4A12 | found words in search results |
| `--shadow-color` | rgba(0,0,0,.14) | rgba(0,0,0,.43) | shadows |
| `--scrim` | rgba(0,0,0,.28) | rgba(0,0,0,.5) | behind dialogs and sheets |
| `--scrim-image` | rgba(0,0,0,.96) | rgba(0,0,0,.96) | behind the image viewer; its text and icons are white, and below the mouse an icon has 15% of white behind it, pressed 25% |

Contrast (light / dark), the worst place each pair is used:

| Pair | On `--bg` | On `--sidebar` | On `--hover` | On `--accent-soft` | On a selected sidebar row |
|---|---|---|---|---|---|
| `--text` | 16.5 / 14.3 | 15.2 / 15.1 | 14.5 / 11.3 | 14.4 / 11.4 | 13.1 / 11.0 |
| `--text-dim` | 8.0 / 8.7 | 7.5 / 9.1 | 7.1 / 6.9 | 7.1 / 6.9 | 6.4 / 6.6 |
| `--text-faint` | 5.2 / 5.8 | 4.9 / 6.1 | 4.6 / 4.6 | 4.6 / 4.6 | **not allowed**: use `--text-dim` |
| `--link` | 5.6 / 7.0 | 5.2 / 7.4 | 4.9 / 5.5 | 4.9 / 5.6 | not used |
| `--danger` | 5.6 / 7.1 | 5.2 / 7.5 | 4.9 / 5.6 | on `--danger-soft` 4.9 / 5.8 | not used |
| `--warn` | 5.5 / 10.4 | 5.1 / 10.9 | 4.8 / 8.2 | on `--warn-soft` 4.9 / 8.1 | not used |

White on `--accent-fill` 4.9 / 4.6, on `--danger-fill` 5.2 / 5.2. `--bg` text on a `--text` tooltip 16.5 / 14.3.
Not text (3:1 is enough), the worst of `--bg` and `--sidebar`: `--accent` ring 4.5 / 5.4, `--ok` 3.7 / 8.4,
`--control` 3.6 / 4.0. On a selected sidebar row, for the presence dots: `--ok` 3.2 / 6.4, `--control` 3.1 / 3.1.

**Avatar colours** (no picture): white initials on one of eight, the same in both themes, picked by
user id mod 8: #6E56B5, #2F7A5B, #4A5FA5, #A8563A, #8A6420, #2A7480, #5A6B7F, #9A4673. White on each is 5:1 or
more. None is the accent or the delete red, so a face never looks like a button.

**Theme.** `data-theme="light|dark"` on `<html>`. The choice (`system`, `light`, `dark`; default
`system`) is kept in the browser. `/theme.js`, a small blocking file in `<head>` (the CSP allows no
inline script), sets it before the first paint. `<meta name="theme-color">` follows `--sidebar`.

### Type

Inter (variable, roman and italic, OFL), served by moot, `font-display: swap`. The fallback is an `@font-face`
named `Inter fallback` with `src: local("Arial"), local("Liberation Sans")` and Inter's metrics (`size-adjust`, `ascent-override`,
`descent-override`), then `system-ui`, so nothing moves when Inter arrives. Code: `ui-monospace, "SF Mono", Menlo, Consolas, monospace`.
Weights 400, 500, 600. Tabular numbers for times, counts and sizes. No capitals-only text.

| Name | Desktop | Phone | Weight | Use |
|---|---|---|---|---|
| `tag` | 11/16 | 12/16 | 500, pills 600 | count pill, tag, shortcut hint |
| `small` | 12/16 | 13/18 | 400, labels 500 | times, hints, topic, section labels, day label, field labels |
| `ui` | 14/20 | 16/22 | 400, buttons and the first line of a list row 500, the workspace's name and the heading of a group in a page 600 | sidebar, buttons, menus, inputs, dialogs, tables |
| `message` | 15/22 | 16/24 | 400, author 600 | message text and composer |
| `code` | 13/20 | 14/20 | 400 | code |
| `title` | 17/24 | 17/24 | 600 | page, pane and dialog titles, the workspace's name beside a back arrow |
| `hero` | 22/28 | 22/28 | 600, −0.01em | sign-in pages, the start of a conversation |

No other size exists. Unread is weight 600, never a colour.

### Spacing, radius, shadow, motion, order

| Token | Values |
|---|---|
| Spacing | 4, 8, 12, 16, 24, 32, 48 px. 2 px is allowed only inside a component (icon to edge, grouped messages) |
| `--gutter` | 20 px desktop, 12 px phone: the left and right edge of the header, messages, dividers and composer |
| Control height | 28 (`sm`), 32 (`md`), 40 (`lg`, sign-in pages). Phone: 44 for all |
| Radius | 4 (code, tag, `@handle`), 6 (controls, list rows), 8 (cards, menus, composer, images), 12 (dialogs, sheets' top), full (people, pills, reactions) |
| `--shadow-sm` | `0 2px 8px var(--shadow-color)`: message toolbar, "Jump to latest" |
| `--shadow-md` | `0 8px 24px var(--shadow-color)`: menus, popovers, toasts |
| `--shadow-lg` | `0 18px 48px var(--shadow-color)`: dialogs, sheets |
| Motion | `--fast` 100 ms (colour, opacity), `--base` 160 ms (menus, dialogs, toasts: fade and 4 px move), `--slow` 220 ms (phone pages and sheets slide). Easing `cubic-bezier(.2,0,0,1)`; leaving takes `--fast` |
| Reduced motion | `prefers-reduced-motion`: no movement, fades of 100 ms only; the message flash becomes a still tint for 1.6 s; spinners and skeletons stand still |
| Never animated | new messages arriving, switching conversation, list order |
| Order (z-index) | message toolbar 5, page bar over a list 10, pane over the conversation 20, sheet scrim and sheet 40, dialog scrim and dialog 50, menu, popover, completions 60, toast 70, tooltip 80 |

### Icons

The house icons: 16 × 16 grid, 1.5 px stroke, round caps, `currentColor`, no fill. Ported as path
data from Helico's icon set into `components/ui/icon.tsx`; no icon library
(shadcn/ui's Lucide imports are replaced when a component is added). Shown at 16 px, on phones 20 px in
controls. Ported: hash, lock, plus, search, chevrons, close, check, menu, user, users, link, copy, edit,
leave, trash, settings, doc, eye, eye-off, warning, info, clock, arrow-down, external, send, comment, image,
smile, device, sun, moon, play. `more` is drawn with a 2 px stroke. New ones:

| Icon | Paths |
|---|---|
| bell | `M8 2a4 4 0 0 1 4 4c0 3.2 1.3 4.6 1.5 5h-11C2.7 10.6 4 9.2 4 6a4 4 0 0 1 4-4z` · `M6.6 13.5a1.6 1.6 0 0 0 2.8 0` |
| bell-off | `M2.5 2.5l11 11` · `M5.6 2.8A4 4 0 0 1 12 6c0 1.6.3 2.7.7 3.5` · `M4.1 5.3C4 9.2 2.7 10.6 2.5 11h8.5` · `M6.6 13.5a1.6 1.6 0 0 0 2.8 0` |
| screen (the system's theme) | `M2 3h12v8H2z` · `M8 11v2.5M5.5 13.5h5` |
| paperclip | `M13.4 7.1l-6.1 6.1a3 3 0 0 1-4.24-4.24l6.4-6.4a1.5 1.5 0 0 1 2.12 2.12l-5.6 5.6` |
| at | `M8 5.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 0 1 0-5z` · `M10.5 5.5v3.2a1.6 1.6 0 0 0 3.2 0V8a5.7 5.7 0 1 0-2.3 4.6` |
| bot | `M3.5 5.5h9a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1z` · `M8 5.5V3` · `M6 8.5v1M10 8.5v1` |
| webhook | `M10.5 5.6A2.8 2.8 0 1 0 6.6 7.8L4.5 11.5` · `M4.6 9a2.8 2.8 0 1 0 2.8 3.2h4.1` · `M8 5l2.3 4a2.8 2.8 0 1 1-.4 4.5` |
| keyboard | `M2.5 3.5h11a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1z` · `M4.5 6.5h.01M8 6.5h.01M11.5 6.5h.01` · `M5 9.5h6` |
| key | `M5 7.5a2.8 2.8 0 1 1 0 5.6a2.8 2.8 0 0 1 0-5.6z` · `M7 8.3l5.8-5.8` · `M10 5.3l2.2 2.2` |
| download | `M8 2.5v7.5` · `M4.5 6.5L8 10l3.5-3.5` · `M3 13.5h10` |
| ban (Deactivate) | `M8 2.5a5.5 5.5 0 1 1 0 11a5.5 5.5 0 0 1 0-11z` · `M4.1 4.1l7.8 7.8` |
| archive | `M2 3h12v3H2z` · `M3.2 6v7.2h9.6V6` · `M6.5 8.8h3` |

### Changes from the house look

| Change | Why |
|---|---|
| `--text-faint` darker (light) and lighter (dark) | the house values are 3.1:1 and 3.8:1; times and hints are read all day |
| `--accent-fill` and `--link` split from `--accent` | white on the dark accent is 3.2:1; the light accent as a link on hover is 4.3:1 |
| `--danger`, `--warn` darker in light | they carry text here |
| `--text-dim` further from `--text-faint` | two greys that look the same are one grey |
| `--control` darker (light); `--hover` lighter (dark) | 3:1 on the sidebar; a hover that shows on menus too |
| Avatar colours quieter | eight bright circles beside the text would be the loudest thing on the screen |
| UI text 14 px, messages 15 px (house: 13) | reading is the job; 13 px beside 15 px looks like two apps |
| Section labels in sentence case, 12 px | plain English, and there are only two |
| Sidebar 256 px (house: 240) | channel names at 14 px |
| No status bar, no toolbar, no rail | nothing to count; connection shows only when it is lost. The workspaces are in the menu behind the name: most people have one |
| Phone starts on the list, not on a sheet over the content | people open a chat app to see who wrote |
| Toasts on `--surface`, not inverted | they sit over message text for longer here |

## 3. Layout

### Desktop, 1100 px and wider

```
┌ sidebar 256 ───┬ conversation, at least 400 ──────────────┬ right pane 400 ───┐
│ ▣ Workspace  ▾ │ # general  topic…            ⚇ 12  ♢  ⋯ │ Thread  #general ✕│ 52 header
│ [⌕ Find…    ⌘K]├──────────────────────────────────────────┼───────────────────┤
│ Channels     + │                                          │                   │
│ # general      │  messages                                │  replies          │ scrolls
│ Direct mess. + │                                          │                   │
│ ● Daan       1 │                                          │                   │
├────────────────┤ ┌ composer ─────────────────────────────┐│ ┌ composer ──────┐│
│ ◍ You        ⚙ │ └───────────────────────────────────────┘│ └────────────────┘│
└────────────────┴──────────────────────────────────────────┴───────────────────┘
```

| Part | Width | Rule |
|---|---|---|
| Sidebar | 256 | fixed |
| Right pane | 400 | fixed; the conversation keeps at least 400 beside it |
| Message text | at most 680 | left aligned; the row and its hover go edge to edge |
| Code blocks, tables | at most 800 | they scroll sideways inside |
| Settings content | at most 720 | left aligned, 32 px from the navigation, and so is the title in its header |
| Dialog | 480 | 400 for confirmations, 560 for the palette; top at 12vh, height at most 76vh, the body scrolls. Where toasts need more than that above it, it starts 8 px below them. In less than 272 px of height, as on a phone on its side beside its keyboard, it starts 8 px from the top, takes all but 8 px of the rest, and scrolls as a whole, with its title and its buttons: else nothing would be left for the field |

The page never scrolls; only the lists do.

### In between, 700 to 1099 px

The sidebar stays. The right pane covers the conversation instead of sitting
beside it, with a back arrow in place of the ✕. Nobody gets to what is under it, and it keeps its place there.

### Phone, below 700 px

One pane at a time. Each pane is a route, so the browser's back works. The arrow in a header goes back in the browser's history when the page was opened from the one it leads to, and otherwise takes its place: a person never goes round in a circle. Opening slides in from the right, back slides out.

```
 /                         /c/7                      /c/7/t/42
┌─────────────────────┐  ┌─────────────────────┐  ┌─────────────────────┐
│ ▣ Workspace ▾     ◍ │  │ ‹ (# general)  ♢  ⋯ │  │ ‹ Thread  #general  │
│[⌕ Find a channel…  ]│  ├─────────────────────┤  ├─────────────────────┤
│ Channels          + │  │ messages            │  │ replies             │
│ # general           │─▶│                     │─▶│                     │
│ Direct messages   + │  ├─────────────────────┤  ├─────────────────────┤
│ ◍ Daan            1 │  │ (⌾ Message      ☺ ➤)│  │ (⌾ Reply       ☺ ➤) │
└─────────────────────┘  └─────────────────────┘  └─────────────────────┘
```

- The sidebar is the home page; your avatar moves to its top right and opens the same menu.
- **Header:** ‹ ("Back to your conversations"), whose arrow stands on the gutter while its 44 px target begins at the edge of the screen, then icon and name as one button that opens the people page (in a direct message: the profile, and a status stands below the name), bell, ⋯. The ⋯ sheet starts with the channel's name and full topic, then "People" with the count, then the menu of 5.3.
- **The back arrow carries a pill** with the sum of the pills of all other conversations.
- **Nothing needs a hover.** The sheet of a pressed message starts with its author, full date and time, and "Edited 09:25" on a line of its own when it was. Copy on code and ⋯ on files are always visible; what a picture has there is in the viewer.
- Every control measures 44 × 44 px or more. A smaller drawing sits inside it: a reaction (32 px high), an avatar beside a message (36 px). An author's name is not a control here; the avatar is.
- Dialogs, menus, popovers and the emoji picker are bottom sheets (12 px top radius, a 36 × 4 px grab bar, height at most 90%). The text of a menu starts 16 px from the edge, that of a dialog 24 px, as on a desktop: a menu keeps the 16 px for its rows, whose ground goes to 8. The profile, the people list and search are full pages.
- Safe areas come from `env(safe-area-inset-*)`. The viewport has `interactive-widget=resizes-content`; on iOS the shell's height follows `visualViewport.height` (`lib/screen.ts`), so the composer sits on the keyboard, and so does a sheet. Beside a keyboard there is no home bar to stay clear of.
- **How pages slide:** from one page to another, whatever leads there: a press, the arrow, or the browser's Back, but not when the browser has shown that itself under a finger that swiped. Never from one conversation to another (section 2, "Never animated"). A toast stays where it is. A browser without view transitions shows the next page at once.
- Text fields are 16 px, so iOS does not zoom. Nothing scrolls sideways except code blocks and tables.
- **A phone on its side** is 700 px and wider: it has the layout and the sizes of a desktop, and so has a tablet. Only the text in fields is 16 px on every touch screen.

### Routes

Of the server:

| Path | Shows |
|---|---|
| `/` | signed out: goes to `/login`. With one workspace: goes to it. With more: to the last one this browser had, else the list of 5.15. With none: says so |
| `/setup#<token>`, `/login`, `/link#<token>` | the signed-out pages |
| `/server`, `/server/<page>` with `workspaces`, `people`, `health`, `actions` | the server's settings, for a server admin |
| `/account/tokens` | the access tokens of the server ([5.13](#access-tokens-of-the-server-accounttokens)), for everybody with an account. The server sends people here when a program has no token of the server, or one that may not do what it asked. Signed out: signs in first and comes back |
| `/account/allow#<secret>` | what a program asked for, and No and Allow ([5.16](#516-allow-accountallow)). Signed out: signs in first and comes back |
| `/kit/<part>` | every component, in six parts; not linked, loaded on its own, needs no sign-in |

Of a workspace. All of them are behind its address, which this page leaves out: `/c/7` is `/stroopwafel/c/7`. The router has
`/<workspace>` as its base.

| Path | Shows |
|---|---|
| `/invite#<token>` | joining this workspace |
| `/` | phone: home. Wider: goes to the last conversation, else `#general`, else the first channel |
| `/c/<channel>` | a channel or a direct message; `?m=<message>` jumps to a message. `<channel>` is the id; a name works too and is replaced by the id |
| `/c/<channel>/t/<root>` | the thread in the right pane; `?m=` jumps to a reply |
| `/c/<channel>/people`, `/c/<channel>/u/<user>` | people, a profile, in the right pane |
| `/channels` | channel browser |
| `/search?q=&in=&from=&since=&until=` | search. `since` is a number of days, 7, 30 or 365, or the first day of two, `2026-03-02`; `until` is the last one |
| `/settings`, `/settings/<page>` with `profile`, `account`, `notifications`, `tokens`, `people`, `invites`, `bots`, `webhooks`, `actions`, `workspace` | settings; `/settings` is the list on a phone and Profile when wider. The server sends people to `tokens` when a program has no token, or one that may not do what it asked |
| anything else | not found |

**Another workspace is another page load.** The switcher is a list of links, and none of them stays inside the app: the cache, the
stream and what was typed belong to one workspace, and so nothing of one can show in another. That holds for Back too: a page that
the browser had kept as it was loads again, and shows only its background until the new one is there.

Kept in the browser (`localStorage`, prefix `moot.`): `theme`, `user` (the id of the account whose all the rest is; a page has it from `account.show`), `workspace`
(the address of the last one). For each workspace, with its id in the name (`moot.3.last`):
`last` (conversation), `draft.<channel>` and `draft.<channel>.<root>`, `edit.<channel>.<message>` (a change that is not saved),
`unsent` (messages the server has not taken), `emoji` (recent), `push/<address>` (notifications `on` or `off` here). Signing out clears all but `theme`, for every workspace, and the notifications of moot that this device still shows.
So does the sign-in of somebody else. When the session was ended from another device, only those notifications go, and the rest waits for
whoever comes back; when moot is closed there, they go once it opens. In the
tab alone (`sessionStorage`): the link of `/setup`, `/link` and `/invite`, and what was typed there, until there is an account; that of `/account/allow`, until the tab is closed: a reload still says "Done."

## 4. Components

All in `ui/src/components/ui/`, on Base UI. No other folder styles a primitive. States every control has:

| State | Look |
|---|---|
| Hover | `--hover` behind it, `--fast` |
| Active | `--pressed`: the hover colour with 6% `--text` mixed in |
| Focus (keyboard only) | 2 px `--accent` ring, 2 px away; inside a list or menu 0 px away. The composer is the one exception: its border turns `--control` and there is no ring, because it has the focus nearly all day |
| Disabled | 50% opacity, no hover, `aria-disabled`; a tooltip says why when it is not obvious |
| Loading | a 14 px spinner in place of the icon or before the label, same width, `aria-busy`, presses ignored. An `sm` button without an icon has no room for it: there it lies over the label. What was pressed is also busy while a part of the app that it opens is still on its way |
| Error | `--danger` border and a message under it |

| Component | Variants and sizes | Notes |
|---|---|---|
| `button` | `primary`, `secondary` (border), `ghost`, `danger`; `sm` `md` `lg`; optional icon left | padding 12 (`sm` 8, `lg` 16); at most one primary per view |
| `icon-button` | `ghost`, `outline`, `primary` (send); 28, 32, phone 44 | always a name and a tooltip. On a phone the ring of a `ghost` is drawn inside its 44 px, because they may end at the edge of the screen |
| `input` | text, search (icon, clear), with prefix (`#`, `@`: their icons, not typed letters, or a text such as `chat.example.com/`), with suffix button, a day (the browser's own field for one); `md` `lg` | placeholder never replaces the label |
| `number-line` | | a sentence with a number to fill in, 56 px wide: "The link works for 7 days". The word behind it follows the number. With the focus, and after an error, the number is selected: what one types takes its place |
| `textarea` | grows with its text | |
| `field` | label, control, hint, error | error takes the hint's place, and goes away at the first letter that is typed; linked with `aria-describedby`; a press on the label gives the control the focus and changes nothing. A `Form` around the fields gives the first wrong one the focus. It is sent once: until there is an answer, and after a good one, it takes no other press. An answer that is late says nothing about a field that was typed in since |
| `select` | `md` | list as wide as the trigger; phone: sheet |
| `filter` | nothing picked, something picked | a button that says what holds: "In: any channel". Picked: `--hover` behind it and the value in 500. It opens a `menu` with a radio group, or for many choices a `popover` with a `command-list`, where the one that holds has a tick |
| `combobox` | one, many (chosen ones as chips, `--hover` with a `--border-strong` line; a bot has its tag). A single one has its icon or face before its name | people and channels. What starts with the text comes first, and matched letters are 600, as in a `command-list`. The first match is highlighted, and nobody while the field is empty, until an arrow key or the mouse goes to a row. Enter picks the highlighted one, and so do Tab, which then goes on, and the button of the form, which then sends it. Typed text that nobody was picked for stays when the list closes, and the form does not go without it. When it matches somebody, Enter and the button open the closed list again. When it matches nothing they close the list, and the field shows its error; with somebody picked already the error is that nobody matches. The list opens 8 below the field, clear of its ring; above it only when there is no room. In a dialog on a phone the sheet grows once to have that room, and stays so. A hint or an error stands in it, 4 below the field as always, and does not show while the list is over it |
| `checkbox`, `radio-group`, `switch` | one size | unchecked in `--control`; the whole label is the target. On a phone it has 10 px above and below its text, and at least 44 px |
| `segmented` | 2 to 3 options | theme. On a phone as wide as a field |
| `out-link` | | to a page that is not ours: `--link`, underlined, with the external icon; opens in a new tab |
| `text-button` | | does something from inside a line of text: `--link`, underlined. While it works presses are ignored |
| `code` | | a command inside a line of text, with the look of section 6. It breaks only when it is longer than a line |
| `form-notice` | `info`, `error`, `warn` | one line with an icon on the soft colour; top of a form or page |
| `avatar` | 20, 28, 36, 48, 72; person (round), bot and webhook (22% radius) | picture or initials: two letters, at 20 px one; presence dot: active is filled `--ok`, away (also: no page open) a ring in `--control`; dot 8 px, 2 px gap. Initials are 11, 11, 13, 16, 24 px |
| `avatar-group` | up to 3 at 20 | side by side, 4 px apart |
| `tag` | `neutral` | "Bot", "Admin", "Owner", "Deactivated", "Archived", "Private" |
| `count-pill` | `accent` | 18 px high; "99+" above 99 |
| `kbd` | | the shortcut, for this system: ⌘K or Ctrl K |
| `reaction` | yours, others'; `add-reaction` | the chips of section 6 |
| `tooltip` | text, text and `kbd` | after 400 ms, at once when moving between; `--text` behind, `--bg` text; not on touch, also not when the focus comes to its control |
| `menu` | rows may be links, with a tick for the one that one is at and a `count-pill` at the right; the button that opened it keeps `--hover` behind it while it is open, on `--sidebar` `--pressed`; actions, with icons, `danger` item last after a line, radio group, a note of plain text (the version), submenu-free | 32 px rows, 4 px padding, at least 200 px wide; phone: sheet with 48 px rows. A sheet that is about one thing starts with its name (`title`) and a line about it. Under that there can be a row of `menu-faces`: single emoji to press, 44 px high |
| `popover` | | 8 px from its trigger |
| `dialog` | `form` 480, `confirm` 400 | title left, no ✕ on `confirm`; buttons right, primary last; phone: sheet, buttons fill the width, primary on top |
| `sheet` | bottom | phone only |
| `palette` | | a field with a `command-list` below it, on top of the page; on a phone a page of its own, with an arrow that closes it. The field has the focus at once, so nothing is lost of what is typed right behind the keys |
| `skip-link` | | "Skip to the conversation": the first stop of Tab, and seen only while it has the focus |
| `command-list` | palette, `@` `#` `:` completions | 36 px rows, first one highlighted with `--selected`; matched letters 600, in the handle 500 and in `--text`. In a narrow row, here and in a `combobox`, the handle is cut before the name, and left out when less than 48 px of it would show. For `:` a row is the character and its short name. A bot has its tag at the end |
| `toast` | `info`, `error`; optional action; optional number of a request | top centre of the main area, 8 px under the header (under the `page-bar` when there is one, and on the home page of a phone under the search box), on every size, so it never covers the composer. While a dialog is open: 8 px under the top of the window, and the dialog, the sheet or a phone's palette makes room below them, so that a toast lies on none of it. 5 s, errors 10 s, and 20 s with a number to pass on; an error has a ✕, "Close notice", because what is open has a "Close" of its own; at most 3. The same error again takes the place of the first one, unless its action leads somewhere else |
| `page-bar` | `warn`, `info` | 36 px. In a conversation it lies over the top of the list, under the header, and moves nothing; on other pages it pushes content down. Its button is in `--link` on `info`, and in `--text` on `warn`. On a phone its text and button are `small`, so that the longest line fits |
| `nav-item` | channel, person, action; `selected`, `unread`, `quiet`, `unsent` | 28 px high, icon 16 or avatar 20 in a 20 px column, 8 px gap |
| `section-label` | with an action button | 28 px high, 8 px above |
| `list-row` | one line 44 (phone, with actions: 56), two lines 56; actions right | hairline between rows, which takes no height and is as wide as what is in the row, while the hover reaches 8 px further; optional press; hover when there is something to press. What is new behind it shows as in the sidebar: weight 600 and a `count-pill`, and 400 when there is nothing new, so that the two are told apart. A row that leads a step further into the settings, or to another workspace, ends in a chevron. What is wrong with it takes the place of the second line, in `--danger` and never cut off: the row grows with it. Further details can follow below, also never cut off |
| `card` | | somebody or something with rows of its own: `--surface`, a `--border` line, radius 8. On top a face, the name in weight 600 with its tag, and a line about it, and on the right what can be done with it, behind ⋯; what belongs to it below a hairline. Cards stand 16 apart |
| `request-number` | | the number of a request that went wrong, "Number 7k2m9xqd", `small` in `--text-dim`, with a small copy icon behind it, on a line of its own below what is said, and below the buttons of a message that was not sent. Its tooltip says for whom it is. A press copies it, and it says "Copied" behind it for 2 s; where the browser does not let moot copy, as in `copy-field`. It takes the mouse in 24 px and a finger in 44, and no more room than its line |
| `copy-field` | one line, block | read-only value on `--code` with a `--border-strong` line, Copy button; becomes "Copied" with a tick for 2 s. Where the browser does not let moot copy, the text is selected and the button says "Press ⌘C" or "Press Ctrl C", and on a touch screen "Hold to copy" |
| `progress` | 2 px line | uploads |
| `spinner` | 14, 20 | |
| `skeleton` | line, circle, block | `--hover`, on `--sidebar` `--pressed`; a slow 1.6 s fade; appears only after 150 ms. Shapes below |
| `empty-state` | page, inline | icon 24 in `--text-faint`, one title line, one sentence, at most one button |
| `icon` | 16, 20, 24 | |

Built from these in `features/`: `message`, `message-list`, `composer`, `file-tile`, `emoji-picker`,
`image-viewer`. They use tokens only.

**Anatomy.** The distances that make it look made by one hand. In px.

| Thing | Distances |
|---|---|
| Message | avatar at `--gutter`, 2 below the row's padding; the text column starts at gutter + 48. Name and time on one 20 px line (phone: 22), 8 apart, same baseline. 4 between paragraphs, lists and code; 8 above files; 4 above chips (phone: 8, for their 44 px target) and the thread line. The gap one sees between groups is 10 |
| Day line, unread line | 12 above, 4 below, 12 from label to hairline |
| Composer | padding 8, 8, 6 (top, sides, bottom), text 4 further in, button row 28; 74 high with one line |
| Sidebar | 8 at the sides, rows padded 8; search box 32 high, 8 above the first label; your row 60 high |
| Dialog | padding 24; title to body 16; fields 16 apart; label to control 4; control to hint 4; body to buttons 24; buttons 8 apart |
| Toast | padding 12 and 16; 240 to 480 wide |

**Skeletons** have the shape of what comes:

| Where | Shape |
|---|---|
| Sidebar | a 64 px line where the first label comes, then 7 rows with a 16 px block (phone: 20) and a line, 50 to 80% wide, which starts where the names do; your face and your name |
| Conversation | 6 messages: a 36 px circle, a 96 px name line, 1 or 2 text lines. While the app starts also the header, with a 128 px line, and a block where the composer comes, so that nothing moves |
| Thread | 1 message, the divider, 3 messages |
| People, settings lists | 6 `list-row`s with a circle and two lines; no circle where the rows have no face. A button above the rows has its place too, or is there already |
| Profile | a 72 px circle and 3 lines |
| Search, channel browser | 4 rows of their own height |
| Bots | the button, and one card with one token |
| Account | the passkeys, 2 rows. What stands below them comes with them: nobody knows how high they will be. The same for People below the workspaces of the server, on a phone |
| Settings form | a label line and a 32 px block (phone: 44) per field |
| Invite page | the mark, a title, a line, 2 fields, the hint below the last, and the button |

## 5. Screens and dialogs

Rules for all: the first field of a dialog or page has focus, and a dialog without one has it as a whole, but a confirmation at its first button; Enter submits a form; a press beside a dialog closes it, but not a confirmation, not a form that was typed in, and not what is shown only once; Esc closes the top layer and gives
focus back to what opened it, or to the page when that is gone; the browser's Back closes the top layer in the same way, but after a press the focus gets no ring, and only the next Back leaves the page; going to another page, such as with "Open" on a toast, closes the dialog, whatever is in it, or the menu, or the emoji picker, or the sheet, and that page has the focus, so that nothing is ever typed behind a dialog or into another conversation; a dialog stays, with all that is in it, when the window crosses to another layout; a form button is enabled unless the form is sending (errors show on
press, not while typing); after an error, focus goes to the first wrong field. An unexpected failure of an
operation outside a form is an error toast. "Loading" means the skeleton after 150 ms. A menu item, palette action,
header button or settings row appears only from the milestone that builds what it opens (section 10 has the
milestones), so there is never a dead one.

### 5.1 Signed-out pages

One card, 400 px wide, no border, on `--bg`, its top at 20vh; phone: 24 px from the top, 24 px sides.
The mark (40 px), a `hero` title, one line in `--text-dim`, fields 16 px apart, a full-width `lg` primary button.

```
        ▣                                 ▣                          ▣
        Set up moot                       Join Stroopwafel Software         Sign in to moot
        Name your workspace…              Sanne de Vries invited you.
        Workspace name [            ]     Your name  [          ]    [   Sign in with a passkey   ]
        Address  chat.example.com/[  ]    Handle     [@         ]
        Your name      [            ]     [   Make a passkey    ]    No passkey on this device? …
        Handle         [@           ]     Already have an account?   New here? Ask for an invite.
        [      Make a passkey       ]     Sign in
```

"Make a passkey" checks the fields with `….start`, then opens the browser's own window, then calls `….finish`. While that window
is open the button is loading and says "Look at your browser…". A second button stands beside it, and on a phone below it, both at
full width.

| Page | Calls | States |
|---|---|---|
| Setup | `server.info`, then `setup.start`, `setup.finish` → `#general` of the new workspace | no token in the link: says where to find it, no form. Token refused: the same, in place of the form. Already set up: says so, with "Sign in". Field errors. The passkey was not made |
| Sign in | `server.info`, then `auth.start`, `auth.finish` → where you were going, else `/` | the browser gave none: notice. moot does not know the passkey, or has another address: notice. Too many tries: notice with the wait, button disabled until then. "You were signed out" as an info notice. Not set up yet: says so, no button. The demo: one row for each of the made-up people instead of the button, with their initials at 28 px, not their picture: only who is signed in may see those, `auth.demo` |
| Sign-in link | `server.info`, then `auth.use_link`; then `passkey.start`, `passkey.finish` → `/` | first a button "Sign in on this device", so that opening the page does not use the link up; then "Make a passkey" with "Not on this device" beside it. Ended or wrong: says so, no button. The passkey was not made: notice, and one is signed in all the same |
| Invite, no account here | `server.info` and `invite.show`, then `invite.start`, `invite.finish` → `#general` | loading. No token in the link: says where the link is, no form. Ended: a title that says how (expired, used, cancelled) and a sentence, no form; the same for a link that never worked, and when it ends while somebody types. Handle taken: field error, which also says to sign in when it is yours. Below the form: "Already have an account? Sign in", which comes back to this page. Not loaded: says so, with "Try again" |
| Invite, signed in | `invite.show`, then `invite.join` → `#general` | "Join Stroopwafel Software", as whom, and one button "Join". In it already, whatever the link: says so, and "Open moot". Taken out of it (`me` in `invite.show`): says so, no button |

**A login provider**, when the host has set one up (`provider` in `server.info`). Sign in has a second button "Sign in with {Stroopwafel ID}",
and the form of Invite has it too: it checks the fields as the first does. Both stand below the first button at full width, because a
name can be long. The button loads until the browser has gone to the provider. When it did not work the browser comes back to
the same page with a notice, and the tab still has the token, what was typed and where one was going. Without a provider nothing of
this is there. In place of "Make a passkey, so that you can…" nothing stands in Account for who is connected.

**When passkeys cannot work here.** These pages look before they draw a form or a button (the demo's sign-in page only at the
address). They show one of three notices in its place, the first that fits:

| What is wrong | How the page knows |
|---|---|
| The address: plain HTTP that is not localhost, or an IP address | `isSecureContext` is false, or the host is an address of numbers. (`127.0.0.1` goes to `localhost` by itself; contract, section 6.) |
| Another address than moot's own: HTTPS is in front, but `MOOT_URL` is not set or has another name | `open_url` in `server.info` is not null. The address in the notice is a link to the same page there, with what was behind `#` |
| The browser is too old | there is no `PublicKeyCredential`, or it lacks `parseCreationOptionsFromJSON` |

**Use your passkey again.** Any call can answer that a fresh passkey is needed (`needs_person`, `prove` is `passkey`). One place in the
app deals with it: a `confirm` dialog with one button "Use passkey", then the same call again. Cancel leaves everything as it was.
When another account's passkey was used, the page loads again and is theirs.

For who has no passkey but the login provider `prove` is `provider`, and the same place asks "Sign in with {Stroopwafel ID} again", with one
button "Go to {Stroopwafel ID}". The browser leaves the page and comes back to it. Then the person presses once more, as the dialog says
before they go. When it did not work, a toast says why.

On a phone the button of these pages sticks to the very bottom of the screen while the form is longer than that. On a
screen of less than 560 px, as beside a keyboard, it would cover a field: there it stands after the last one and scrolls with them.

The handle is suggested from the name while the person has not typed one: lower case, spaces to `-`, only allowed
characters; the address from the workspace's name in the same way. Tokens are read from the `#` part, then removed from the
address bar. The tab keeps the token, and what was typed, until there is an account: a phone reloads a page by itself when one
comes back from another app. A new passkey is named after the browser and the system: "Safari on iPhone".

### 5.2 Shell and sidebar

```
▣ Stroopwafel Software ▾ ●       workspace menu; the dot: something new in another one
[⌕ Find a channel…   ⌘K]  opens the palette
Channels               +  new channel
# deploys                 unread: bold
# general                 selected
⚿ money
# random                  quiet (notify: nothing)
# website             (1) messages for you
⌕ Browse channels         /channels
Direct messages        +  new message
◍ Daan Visser          (1)
◍ Jeroen van Oldenb…
◍ Priya Nair, Bram J…    two or more people: first one's avatar
+ Invite people
─────────────────────────
◍ Sanne de Vries           ⚙  your menu; ⚙ opens settings
  Set a status            or the status
```

- **Data:** `client.boot`. Channels you are in, by name. Direct messages by newest message; the first 15 and every one that is unread or has a message that was not sent, then "Show 12 more", which gives the focus to the first of them. Archived channels are not listed, and neither is a direct message that somebody has opened with you and not written in yet, unless you look at it.
- **Bold** when there is something unread (`unread_count`). **Pill**: messages for you (`mention_count`; section 6, Notifications). A row looks like this:

  | Row | Look |
  |---|---|
  | Read | `--text-dim`, weight 400 |
  | Unread | `--text`, weight 600 |
  | For you | `--text`, weight 600, and the pill |
  | Quiet (notify: Nothing) | `--text-faint`, weight 400, never bold; bell-off at 16 px in `--text-faint` where the pill would be |
  | Not sent | as above, and before the pill or the bell the warning icon in `--danger`: a message of yours there, or in a thread of it, was not sent |
  | Selected | on `--selected`, in `--text`; weight and pill as above. Never `--text-faint` |
- **Quiet** is all of it: no number in the tab's title, no dot, no part in the pill of a phone's back arrow, not under "Unread" in the palette, and passed over by the keys for the next unread one. The server counts on, so with another level what is waiting shows at once.
- **Selected** follows the route; in settings, search and the channel browser nothing is selected, except "Browse channels" on its page.
- "Browse channels" stands 8 px below the last channel: from there on the rows do something.
- The rows are a list, and the start of a conversation is a group with the conversation's name: "Invite people" is in both, and in the people pane, and one who hears the page must know which it is. For the same reason the rows with their "+" are the group "Channels": "New channel" is also in the header of `/channels`. "Direct messages" is one too.
- **Switching.** With more than one workspace the menu starts with them, by name: a tick at the one you are in, **bold** with
  something unread, a pill with what is for you, as in the sidebar. A press opens the workspace, at the conversation you had there
  last. What it shows comes from `account.show`, asked at the start, when the tab is shown, when the menu opens, and once a minute
  while the tab is shown.
- **The dot** (8 px, `--accent`) stands behind the name while another workspace has something for you or unread. It is not on a
  phone's back arrow, and not in the tab's title: those are about this workspace.

  ```
  ✓ Stroopwafel Software
    Canal Rowing Club      2
  ─────────────────────────
    Invite people
    People …
    Keyboard shortcuts
  ─────────────────────────
    New workspace              a server admin only
    Server settings            a server admin only
    moot 1.4.2
  ```
- **Workspace menu:** the workspaces, then Invite people, People, Browse channels, Settings, Keyboard shortcuts (not on a touch
  screen, nor in the palette there); for a server admin New workspace and Server settings; then "moot 1.4.2" as plain text.
  When `account.show` says `server_wrong`, a server admin sees a warning by the workspace name and at Server settings, here and in the list of workspaces at `/`. It says "The server needs attention." It is not the dot for another workspace.
  **Your menu:** Set a status (profile settings with that field focused), Settings, Sign out (`auth.logout`; it ends the sign-in
  for all your workspaces in this browser).
- **Browser tab:** `(3) #general · Stroopwafel Software`, the number being all pills together; on other pages their title,
  `Settings · Stroopwafel Software`, with the number too. The favicon gets a red dot (`--danger-fill`, 10 of 32 units, top right) while it is above 0.

| State | Look |
|---|---|
| Booting | the frame with skeleton lines in the sidebar and the main area, both named "Loading" |
| Boot failed | main area: empty state "Can't load your messages" with "Try again"; the frame stays. On a phone the home page keeps its top, and has it below that |
| Just set up | `#general` and "Invite people"; no direct messages |
| Very many | the list scrolls between the search box and your name, which stay |
| Long names | end in "…", full name in a tooltip; the pill never shrinks |

### 5.3 Conversation

```
# general  Everything that concerns all of us.              ⚇ 11   ♢   ⋯
──────────────────────────────────────────────────────────────────────────
─────────────────────────────── Yesterday ────────────────────────────────
◍  Bram Jansen  16:02
   The new dashboard is on staging.
   Have a look when you can: https://…
   (👍 4) (👀 2) (☺)
────────────────────────────────── New ───────────────────────────────────
▌◍  Daan Visser  09:20                                      ┌ ☺  ▤  ⋯ ┐
▌   @sanne can you check the numbers?                        └─────────┘
▌   ◍◍ 4 replies  Last reply at 09:41
                          ( ↓ Jump to latest )
┌────────────────────────────────────────────────────────────────────────┐
│ Message #general                                                       │
│ ⌾ ☺ @                                                              [➤] │
└────────────────────────────────────────────────────────────────────────┘
Priya is typing…                                  Shift+Enter for a new line
```

| Part | What |
|---|---|
| Header, channel | `#` or lock, name (`title`), the tag "Archived" when it is, topic (`small`, one line, "…", full text in a tooltip); people button with the count (opens the people pane), bell (notify menu), ⋯ |
| Header, direct message | avatar 28 with presence, name (opens the profile; "Sanne de Vries (you)" for notes to yourself, here, in the sidebar and wherever else a conversation is named), the tag "Bot" for one, status text; with more people: the first one's avatar, names, people button. The people pane has no "Add people" there, because the people never change. Bell, ⋯ (Copy link only) |
| Channel menu ⋯ | Add people, Edit channel, Copy link, then Leave channel (a private one asks), Archive channel (admin or creator; asks) or Bring it back (admin, archived). In `#general`, which everyone is in: Invite people, Add a bot (while there is one that is not in it), Edit channel, Copy link, and nothing else |
| Bell menu | "Notify me about", radio: As in my settings (`default`), with what those say behind it, muted, such as "Mentions"; Every message, Mentions, Nothing → `channel.set_notify`. Whatever lets you hear something also turns notifications on for this device when they are off, which asks for the permission, or a toast says why they cannot be. Not when you turned them off here yourself. While this device shows none, the menu says so below a line, with "Turn on notifications", or why they cannot be: the level alone would look as if they came. On a phone the sheet starts with the name of the conversation. It opens at what you chose here; a channel that you chose nothing for is as in your settings. The icon is bell-off when you hear nothing, by this choice or by your settings. No bell where nobody can write: not in the channel, archived, or everyone else is deactivated |
| Messages | `message.list`, 50 at a time. Behaviour in section 6 |
| Start of the conversation | when no older message exists: the avatar at 48 px (a channel: its icon at 24 px in a 48 px `--hover` circle), name as `hero`, one sentence, topic, and buttons "Add people" and "Edit channel" (channels only). In `#general`: "Invite people" (primary for an admin) and "Edit channel" |
| Under the composer | a 24 px line that is always there: who is typing on the left; on the right "Shift+Enter for a new line" while there is text, and "Waiting for the upload. Esc to cancel" while a message waits for its files. On a phone there is no such line: who is typing lies over the bottom of the list, 24 px high, on `--bg`, just above the composer, and moves nothing: the list leaves that room below the newest message |

| State | Look |
|---|---|
| Loading | 6 skeleton messages at the bottom of the list |
| Failed | empty state in the list with "Try again"; the composer stays, and what is written then stands below the empty state, which is in the middle of what that leaves free |
| Empty | only the start block |
| A public channel you are not in | messages, no composer; in its place a bar: "You're looking at #design." and "Join channel" (`channel.join`). It is not live: the list is read again when you open it or come back to the window |
| Archived | in its place: "This channel is archived." and, for admins, "Bring it back" (`channel.unarchive`) |
| A deactivated person's direct message | in its place: "Noor el Amrani can't read messages any more." With more people: once all the others are deactivated |
| Not found or not allowed | main area: "There's nothing here for you", one text for both |
| Removed from it while open | goes to `/` with a toast, also from a public one. Of a private one nothing stays in the browser: not its messages, nor what was written there and not sent or saved |

Leaving a public channel happens at once (`channel.leave`) with a toast and "Undo" (`channel.join`); leaving a private one asks first, and has no "Undo".
Archiving asks first (`channel.archive`), with a `primary` button: nothing is lost. Who leaves goes to `/`: the conversation that was open last, and on a phone the list.

### 5.4 Composer

A Markdown text box. Grows from one line to 40% of the window, in whole lines, then scrolls. Border `--border-strong`; `--control` while
focused, with no ring (section 4, Focus). The box goes edge to edge. Its text is at most 680 px wide, as in the list, so the
lines break where they will once the message is sent.

| Thing | Behaviour |
|---|---|
| Keys | Enter sends, Shift+Enter is a new line. On touch screens Enter is a new line and the button sends. Enter while an input method is composing never sends. Mod+B and Mod+I put `**` and `_` around the selection. Up in an empty box edits your last message, if it is loaded |
| Send button | disabled while there is neither text nor a file. `message.send` |
| `@` | at the start or after a space: people in the channel first, then the others (marked "not in this channel"); matches name and handle; inserts `@handle `. Last row, not in a direct message: `@channel`, "Everyone in #general". You and the deactivated are not offered. The button "Mention someone" writes the `@` |
| `#` | at the start or after a space: channels you are in and public ones, not the archived; inserts `#name ` |
| `:` | after two letters: emoji by short name; inserts the character. `:tada:` typed in full becomes the character. The first of them is a letter, "+" or "-", so ":30" opens nothing, and in code nothing changes |
| Completion list | above the box, up to 8 rows, box width up to 400 px. Up, Down, Enter or Tab, Esc, which closes it for this name. Closes when nothing matches. Opens only for who types, and not in a block of code. What starts with the text comes first. It is there in the box of an edit too. Phone: the full width of the screen |
| Files | button, paste, or drop anywhere on the conversation (a `--accent` dashed frame, "Drop files to add them to #general"; "to your message" in a direct message, "to your reply" in a thread). Up to 10. Each uploads at once (`POST /api/v1/files`), one after the other, and shows as a 56 px tile: small picture or type icon, name, size, ✕, a progress line. Three rows show whole. When there are more the list scrolls and fades at its ends, and the file that failed or is on its way comes into view. Failed: `--danger` text and "Try again". Too big, empty, or one too many: never uploaded, an error toast says which one and why. Pasting text that has a picture beside it, as Office does, pastes the text. The files stay while one looks at another conversation, until the page is loaded again. ✕ on one that is there deletes it on the server too (`file.delete`) |
| Send during an upload | remembered: the button spins, the box is read-only, and the message goes when the last file is in. Esc takes it back, and so does taking a file off. It goes also when one is in another conversation by then. When a file fails it does not go, and who is elsewhere gets the toast "Message not sent in #general." Send tries what failed once more |
| Too long | from 500 characters before the limit a counter appears on the line below; past it the counter is `--danger` and send is disabled. It counts as the server does: a face is one character, and spaces at the end do not count |
| Draft | kept per conversation and thread with every letter, restored with its text (not its files) and the caret after it |
| Not sent | see "Sending" in section 6 |
| Edit | the message's text becomes this box in place, with "Cancel" and "Save" (`sm`), and at their left in `--text-faint`, not on a touch screen, "Enter to save, Esc to cancel"; Enter saves (`message.edit`), Esc cancels. No files. Emptying the text and saving asks to delete; of a message with files only the text goes. What is typed is kept like a draft until it is saved or given up: who comes back to the channel finds the edit open, with the list at it (not when the address is about another message). When the message is deleted meanwhile a toast says "That message is gone.", and what was typed goes to the message box, after what is there |
| Phone | one row, 44 px high, a 22 px radius: attach, text, emoji, send (a circle of 36 px in its 44). No `@` button, and no line below but the one with the counter |

### 5.5 Message actions

- **Desktop:** a toolbar at the top right of the row on hover and on keyboard focus: React, Reply in thread, More. 28 px buttons, 14 px above the row's top edge.
- **More:** Copy text, Copy link, Edit (author), Delete (author or admin; `danger`, last).
- **Phone:** press for 400 ms: a sheet that starts with who wrote it, when, and one line of the text, for it can lie over the message; then six emoji (👍 ❤️ 😂 🎉 👀 ✅) and a button for the rest, then Reply in thread, Copy text, Copy link, Edit, Delete. Pressing a message does not select its text.
- In the thread pane there is no "Reply in thread".
- **Delete** asks: a 400 px dialog with "It goes away for everyone." and under it the message as a quote (3 lines at most), "Delete" and "Cancel" → `message.delete`.

### 5.6 Emoji picker

```
┌ [⌕ Search emoji       ] ─────┐
│ Recent                       │   320 × 360, 8 columns of 36 px
│ 👍 🎉 👀 ✅ ❤️ 😂             │   phone: sheet, 7 columns of 48 px or more, as wide as the field
│ Smileys and people           │   one scroll with sticky group labels
│ 😀 😃 😄 😁 …                 │
└──────────────────────────────┘
```

Opened from the toolbar, the "add" chip or the composer. Recent holds 16, starting with the six above. Groups in Unicode's
order; the whole set is `lib/emoji`, loaded when first needed. Arrow keys move, Enter picks, typing searches short names and
keywords. Name and short name of the highlighted emoji under the grid. Picking closes it: `message.react`, or inserts the character. One of yours that you pick again stays: a chip takes it off. States: loading, failed (the recent ones can still be picked), none found.

### 5.7 Thread pane

Header: "Thread", the channel's name (a link, `small`), ✕. Then the root message in full, a divider "4 replies", the replies,
and a composer "Reply…" that sends `message.send` with `thread_id`. Reads `message.list` for that thread. Opens at the newest reply.
States: no replies yet (the divider says "No replies yet"; composer focused), loading, failed, many (loads older on scroll,
"Jump to latest" works), root deleted (its placeholder stays), root not found (closes with a toast, and so it does when a deleted root loses its last reply; what was written there, half or not sent, goes to the message box of the channel, after what is there), not a member (no composer, the join bar; the channel beside it has one too, so this button says "Join channel to reply" and is primary only where the thread lies over the channel).
A few replies stand at the top. There are no day lines: a time from another day has its date. The channel's name leads to the root in the channel. The address of a reply gives way to that of its root.

### 5.8 People and profile

**People pane** (`channel.list_members`): a filter field when there are more than 10, "Add people" row first, 56 px high like the others (in `#general`: "Invite people", and "Add a bot" below it while there is one that is not in it), then two-line rows: avatar with
presence (from M4), name, and handle with the status behind it; active first (from M4), then by name. While somebody points at a row, or is on one, nobody changes places; on a touch screen not until the page opens again. A row opens the profile. On hover ⋯, on a touch screen always: "Remove from channel"
(`channel.remove_member`, admin or creator; asks for private channels, and for the bot that a webhook posts with there; in `#general` only on a bot, and not on your own row: that is "Leave channel"). Who only looks at a channel, or at an archived one, has no "Add people". The header says "People" and the channel's
name; the people button of the conversation closes the pane too. The pane takes the focus as a whole: who opens it wants to
read, and on a phone a keyboard would cover the list. The filter finds a part of a name or a handle, without capitals and accents.
States: loading and failed, both below the filter and the first row, which are there at once; nobody found.

**Profile pane** (`user.show`):

```
 ‹ Profile                    ✕
 ◍ (72)
 Priya Nair
 @priya · ● Active               presence: from M4
 In the office
 [ Message ]                     dm.open
```

The ‹ is there for who came from the list of people, and goes back to it; otherwise the pane closes to the conversation. The address of nobody says "That person doesn't exist". What the pane shows comes from `client.boot`, so it never loads.
Your own: "Edit profile", which opens `/settings/profile`, and "Message", for notes to yourself. A bot: the "Bot" tag and no presence. Deactivated: the tag, no button. A name or
avatar anywhere (message, reaction list, mention) opens this pane. Long names wrap to two lines here.

### 5.9 Dialogs from the shell

A dialog never opens over what somebody has gone on to. Those that make or change something can still be on their way when they
are asked for: what was pressed is busy then (after a menu, the button of that menu; the palette stays open and its row is busy).
The last press counts. A press elsewhere, a key, another page or another layer that opens ends the wait: nothing opens, and nothing is said.

| Dialog | Contents | Calls |
|---|---|---|
| New channel | Name (prefix `#`; becomes lower case with `-` for spaces as you type, and drops a `#` in front; a space at the end goes when you leave the field or send), Topic (optional), switch "Private" with its hint, "Create channel" | `channel.create`, opens it. Name taken: field error. Closed before the answer comes: one stays where one is and the channel is in the sidebar; what went wrong is a toast |
| Edit channel | Name, Topic, "Save" | `channel.update`. Closed before the answer comes: what went wrong is a toast |
| Add people | combobox of people and bots who are not in it, chips, "Add". For a private channel, under the field: how much they can then read, and with a bot picked "Admins can read what a bot can read." | `channel.show` for the number of messages, `channel.add_member` for each. What does not get through stays picked, with the reason above it. Everyone is in it: says so, with "Invite people". In `#general` it is "Add a bot", with the bots alone |
| New message | combobox of people and bots, chips; you are in it too, as the last one, "Sanne de Vries (you)", for notes to yourself, as long as nobody else is picked: who picks somebody else then writes to them; "Open", which waits for the conversation as the palette does. With a bot picked: "Admins can read what a bot can read." | `dm.open`, opens it. Mod+Shift+K. One person and Enter twice is enough. What one types right behind the keys is for this dialog, also when it is slow to come, and never for the message box |
| Invite people | "The link works for 7 days" and "For 10 people", each with a field for the number (1 to 30, 1 to 100), "Create link". Then: the link in a `copy-field`, "Anyone with this link can join until 31 December, 10 people at most. It is shown only once.", "Done". When the link's host is `localhost`: a `warn` notice above it, because the link works only on this computer | `invite.create` |
| New workspace | Name, Address (with the server's address as its prefix; suggested from the name), "Create workspace". For a server admin | `workspace.create`, opens it. Address taken or refused: field error. Closed before the answer comes: one stays where one is and the workspace is in the lists; what went wrong is a toast. At the workspace limit it says so above the fields |
| Keyboard shortcuts | the table of section 7 in two columns: what a key does, and the key | none |
| Image viewer | all of the window: the picture on `--scrim-image`, at most its own size; name, author (cut when it is long), time (on a phone the short one); for the uploader or an admin a bin, Download, ✕; arrows between the message's pictures, also with ← and →. On a phone the arrows are below the picture, with "1 of 4" between them. Esc, Back and a press beside the picture close it. The bin asks on top of it: Cancel and Esc go back to the same picture, with the focus on the bin. When the picture that shows is deleted, the next one takes its place; when none is left it closes | `file.delete` |

### 5.10 Channel browser, `/channels`

Header "Channels" and "New channel". A search field (filters what is loaded), a check box "Show archived". Rows (56 px): `#` or lock, name, "Joined" with a tick; under it "12 people · topic"; right: "Join" (`channel.join`). An archived one has the tag "Archived", and no "Join".
The field looks in names and topics. A row opens the channel, joined or not. Data: `channel.list`. States: loading, failed, nothing matches (with "New channel"), only `#general`.

### 5.11 Search, `/search`

```
[⌕ invoice                                             ✕]
(In: any channel ▾) (From: anyone ▾) (When: any time ▾)
┌───────────────────────────────────────────────────────┐
│ # website                                             │
│ ◍ Daan Visser  2 March, 09:20 · in a thread           │
│   The ▒invoice▒ for March is in the folder…           │
└───────────────────────────────────────────────────────┘
```

Opened with Mod+F (pressed again inside the field, the browser's own search opens) or the last row of the palette. `message.search`,
newest first, 250 ms after typing, from 2 letters. Found words on `--mark`; at most 3 lines of text. In: one channel. From: one
person. When: any time, last 7 days, last 30 days, last year, between two days. The last one puts two fields for a day below the filters, From and To, with the last seven days in them. Both days count, from
midnight to midnight where you are. One that is left empty leaves that side open. A result opens its message in the conversation (`?m=`), or its
thread. Up, Down and Enter work from the field: Down goes to the first result and from one to the next, Up back to the field, and Enter in the field
opens the first one (on a phone it closes the keyboard). Back returns to the same results and place, and on a phone so does the arrow of the conversation, also after a thread that a result opened.
The text of a result is without its marks and on one line; when the word is a long way in, it starts shortly before it. The results of
the last word stay, at half strength, until the new ones are there. States: start (what can be found), loading, results, more on scroll, none (offers "Search everywhere" when a filter is set), failed.

### 5.12 Command palette, Mod+K

560 px at 12vh; phone: a full page. Its header is 60 px high where that of other pages is 52, because the ring of the field needs 4 px
above and below; its arrow stands on the gutter as theirs. One field, with "Clear" once there is text in it, then groups:

| Field | Groups |
|---|---|
| Empty | "Unread" (all), "Recent" (up to 8), "Actions" |
| Text | "Channels and people" (by name and handle, best match first), "Actions", and last "Search messages for “text”" |

Actions: New message, New channel, Browse channels, Invite people, People, Notifications, Settings, Keyboard shortcuts, Use the light / dark / system theme, Sign out.
A person opens with `dm.open`. Until the conversation is there the palette stays, with a spinner in that row, and takes no other text or row: the message box behind it is that of another conversation. When it fails a toast says so, and the palette is as it was. Esc goes back, and the answer then leads nowhere. The first row is selected; Enter opens it. Nothing matches: only the search row.

- **Unread** and **Recent** are the conversations with the newest messages, those first. The one that is open is in neither, and an unread one is not in Recent too.
- **Channels** are yours and the public ones, but not the archived ones. What starts with the text comes before what has it further on. With `#` in front there are channels only.
- **The theme that it has** is not offered.
- Mod+K again closes it, and so does going to another page. It does not open over a dialog or a menu. An action that opens a dialog gives the focus back to what had it before the palette.
- **People** are everyone but you and the deactivated. Direct messages with more people are found by any of the names, and so is one with somebody who is deactivated. With `@` in front the handle is looked for.

### 5.13 Settings

The sidebar becomes the navigation; the conversation is one press away. Every page has a title and at most one primary button.

```
‹ Back to chat        Notifications
You                   ─────────────────────────────
  Profile
  Account             content, 720 px at most
  Notifications
  Access tokens
Workspace
  People
  Invites
  Bots        (admin)
  Webhooks    (admin)
  Who did what (admin)
  Workspace   (admin)
```

| Page | Contents | Calls | States beyond loading and failed |
|---|---|---|---|
| Profile | Picture (72 px, "Change picture", "Remove"; the browser crops to a square of at most 512 px before upload), Name, Status (80 characters), "Save changes", and the line "For Stroopwafel Software only." when one is in more than one workspace; below a line, "On this device": Theme (System, Light, Dark) | `POST /api/v1/files`, `user.update` | saved toast, leaving with changes asks |
| Notifications | "On this device": a switch. "Notify me about": Mentions, direct messages and my threads / Every message / Nothing. "Set one channel apart with the bell at its top." Last, "On all my devices": "Turn off on all my devices", which does it at once and says so in a toast. A device that was off or away hears of it the next time that moot opens there: its switch is off then. Not one where you were signed out in between: there they can come back when you sign in again | `push.key`, `push.keep`, `push.unsubscribe`, `user.update` | off, on; blocked in the browser, iPhone not installed, a browser that has none: then a notice says why, in place of the switch. With more than one workspace: "For Stroopwafel Software only." |
| Account | "The same in all your workspaces." Handle, "Save". **Passkeys**: rows with the name, "This device" for the one of this session (`current`), "Last used today", for one of another host name "Does not work here. Made at chat.old.example."; ⋯ Rename, and Remove (asks) while another one that works here is left. "Make a passkey here" when none is that of this session, because it came in by a link, and "Add a device", which makes a sign-in link: shown once in a `copy-field`, with what to do with it. **Where you are signed in**: rows "Firefox on Linux", "Active now" or "Last used 2 March", the "This device" tag, "Sign out"; below them the line about access tokens (section 8), then any sign-in links made by others in the last year, by whom and when. Between the two, with a login provider, **Sign in with {Stroopwafel ID}**: "Connect", or that it is connected and "Disconnect" (asks) while a passkey that works here is left | `account.update`, `passkey.*`, `account.sign_in_link`; `provider.start`, `provider.disconnect`; `auth.list_sessions`, `auth.revoke_session` | handle taken, the last passkey (no Remove, and why), link made, only this session; connected or not, connected without a passkey (no Disconnect, and why) |
| Access tokens | what they are for; rows: name, what it may do ("Manage until 3 January"), "Last used today", or how many calls in the last hour, "Revoke" (asks); "New token" → name, and what it may do: Read, Write (chosen) or Manage, each with a line that says it; with Manage also for how many days, 7 when nobody changes it → shown once in a `copy-field`, with the command `moot login <address>` and the MCP address `<address>/mcp` below; `<address>` has the workspace in it. "For Stroopwafel Software only." At the end of the page a line leads to the [access tokens of the server](#access-tokens-of-the-server-accounttokens) | `token.list`, `token.create`, `token.revoke` | none yet, just made |
| People | search; rows: avatar, name, handle, role tag, "Message" (`dm.open`); "Invite people". Admins also get ⋯: Make admin, Make member (asks, because what it stops does not come back), Deactivate (asks), and a "Deactivated" group with Reactivate. The menu says what a new role does to their tokens, and the group as what somebody comes back. A bot has "Message" only: the rest is on Bots. An owner also gets Make owner (asks), and ⋯ on other owners | `user.list`, `user.set_role`, `user.deactivate`, `user.reactivate` | as a member, as an admin, very many. Your own row has no ⋯; for an admin an owner's row has none |
| Invites | for everyone; an admin sees all, others their own. "New invite" above the rows. A row: "Made by Daan Visser" or "Made by you", below it "3 of 10 used · Ends in 6 days" (on the last day in hours, in the last hour in minutes), and "Revoke" (asks). After it the first control of the page has the focus | `invite.list`, `invite.create`, `invite.revoke` | none open |
| Bots | one card per bot: avatar, name, handle, its tokens (name, what it may do, last used, Revoke), "New token" with Read or Write, ⋯ Edit (Name, Handle, Status, Picture), Deactivate (asks); "New bot" (Name, Handle) then its first token, shown once. Below the cards the group "Deactivated", when there is one: a row for each, with Reactivate. The bot of an incoming webhook has no tokens: its card says so and leads to Webhooks, and its ⋯ has Edit alone, because it goes with its webhook | `user.list`, `user.create_bot`, `user.update`, `token.*`, `user.deactivate`, `user.reactivate`, `webhook.list` | none yet, just made, one that is out |
| Webhooks | What the two kinds are. "New webhook" opens a menu: Incoming webhook, Outgoing webhook. Two groups, each only when it has a row. "Incoming": name, channel; when its maker is no longer an active admin, in `--danger` behind the channel: "#deploys · Stopped, because Daan is no longer an admin. Make a new one." "Outgoing": all of it whole, in as many lines as it needs, because whose a host is stands at its end. Its name, which is the host that it sends to when nobody gave it one; "Made by Daan, 2 March, 09:20", with the host before it when the name is another: "status.example.com · Made by …". Never the whole address. "Stopped, because …" in the same way. Below each, incoming and outgoing: when one last arrived, how many in the last hour and, if any, how many wait. When one failed: when and why, in `--danger` until one gets through again. Delete (asks). "New incoming webhook": Name, Channel → its address, shown once, with a `curl` line, and that nothing is signed. "New outgoing webhook": Address, with the hint "It gets everything that happens in public channels.", and Name (optional) → its signing secret, shown once, and how one checks the signature | `webhook.list`, `webhook.create`, `webhook.delete` | none yet, just made, stopped |
| Who did what | Changes to this workspace in the last year, newest first. Filter by handle or id, show older actions. | `workspace.list_actions` | none yet |
| Workspace | Name, "Save changes"; its address as text; who can delete it, and for a server admin the way there; version and a link to the docs | `workspace.update` | saved |

On a phone a table row keeps its first two facts and puts actions behind ⋯. What only brings something back is a button there too: Restore, Reactivate.

`/settings` is Profile. On a phone, which has no navigation, it is the list: Profile, Account, Notifications, Access tokens, People, Invites and, for an admin, Bots, Webhooks, Who did what and Workspace.
The arrow leads back to that list, but from Profile to where one pressed "Set a status" or "Edit profile".

A picture that somebody picks, and one that they remove, shows on the page alone until "Save changes", as what they type does. Whoever leaves
with changes is asked first, whatever way they go: a link, the browser's Back, the palette, signing out. Before it loads another
page or closes the tab, the browser asks in its own words.

**Server settings**, `/server`. The same page with its own navigation, "Workspaces", "People", "How it is" and "Who did what", and "‹ Back to Stroopwafel Software"
(or "‹ Back" when one is in none). Below those four stands "You", with "Access tokens". The warning on Server settings leads on to the same mark at "How it is".

| Page | Contents | Calls | States beyond loading and failed |
|---|---|---|---|
| Workspaces | "New workspace". Rows: name, address, "12 people"; "Open" when it is yours, and nothing in its place when not. On a phone the row itself opens it, and has a chevron before ⋯. ⋯ on every row: Delete, which asks. Below them: "You see the workspaces, not what is in them. To get in, ask somebody there for an invite." Then, when there is one, the group "Deleted": the name, who did it and when it is gone, and "Restore", which does it at once. While it does, that button is busy, and what went wrong is a toast. On a phone, which has no navigation, the last four rows lead to People, How it is, Who did what and Access tokens | `workspace.list`, `workspace.create`, `workspace.delete`, `workspace.restore` | address taken, one that was deleted |
| How it is | What is wrong now, with a sentence each on what to do, or "All is well." Version, start and connections. "Copy for a bug report" copies only the text of `moot server check`. Disk space, workspaces by id with sizes and times, pushes, webhooks, the login provider and where the settings came from. Then "Last problems", newest first: the last line, how often, first and last time, and request numbers. Filter by the number under an error. Then "Log more for a while" ([log](log.md#3-how-the-server-is)). | `server.check`, `server.list_problems`, `server.set_log` | nothing wrong, warnings, no problems, logging more |
| Who did what | Changes to the server in the last year, with the same controls as for a workspace. | `server.list_actions` | none yet |
| People | search; rows: name, handle, the workspaces they are in (or "In no workspace"), tag "Server admin"; ⋯ Make a sign-in link (asks, then shown once), Make server admin, or No longer server admin (both ask) | `account.list`, `account.sign_in_link`, `account.set_admin` | very many, link made, the last server admin (no such action) |

**Log more for a while.** The current levels and time for slow requests. While a change lasts, the id of the account that made it, until when, and "End now".
Give a log level for all parts or for some, a time for slow requests, or both. The change lasts 15 minutes unless one gives minutes or hours, up to 24 hours.
"Log more" never ends a change with a blank form. The page asks for the numbers again after a change, when the time is up, and once a minute while open.

#### Access tokens of the server, `/account/tokens`

For everybody with an account, and so not under `/server`. It stands in the frame of the server's settings; whoever is no server admin has only "You" with "Access
tokens" in the navigation. On a phone the arrow leads back to the workspace that one came from, or to Workspaces from there.

It is the page of a workspace's tokens with other words: what they are for, "New token" with the same form, the secret shown once with the command
`moot login <url>` and the MCP address `<url>/mcp`, where `<url>` is the address of the server, a row for each with "Revoke" (asks), and the same states: none yet, just made, not
loaded. It calls `account.list_tokens`, `account.create_token` and `account.revoke_token`. The first asks for the passkey when the last time was more than 10
minutes ago, as everywhere.

### 5.14 When something is wrong

| State | Shown |
|---|---|
| Stream lost for less than 3 s | nothing |
| Longer | `page-bar` (warn) over the main area: spinner, "Reconnecting…" |
| Longer than 30 s | the same bar: "Can't reach moot. Trying again in 8 s." and "Try now". It counts down, and while it tries it says "Reconnecting…" and keeps the button. The seconds are not read out. Everything loaded stays readable; the composer works, and what you send says "Not sent." with "Try again" (section 6) |
| Where the bar is | under the header of what is in front: the page, on a phone also the list of conversations, and in a window without room for two panes the right pane. Never twice. In a conversation no message moves for it: the list starts below it, so that the first one can be read too. In a right pane it takes room of its own, and what is below it goes down |
| Back again | the bar goes away, and a focus on its button goes to the page. What could not load meanwhile loads now. The stream sends what was missed, or `reset` and then `client.boot`; your place and drafts stay |
| Server was updated (the `version` in a `ping` differs from the one in the first `client.boot` of this page load) | `page-bar` (info): "moot was updated." and "Reload". A part of the app that loads late and is gone after an upgrade reloads the page by itself: once, and only when the server answers. After that it is a screen that crashed |
| Somebody else has signed in to this browser, in another tab | the page loads again, and is theirs. A tab that slept through it does the same before it connects |
| Any call answers "not signed in", or the stream closes with `signed out` | the app tries once more after 0.2 s, because a passkey that was used in another tab has just changed the cookie. The same again: `/login` with "You were signed out."; signing in returns to the same page; drafts stay (a new person's sign-in clears them). Who was not signed in in this browser before gets the plain sign-in page, without the notice |
| The workspace is not there for you: a wrong address, you were taken out of it, or it was deleted | a page of the server, without a sidebar: "There’s no workspace here for you", why, and "Go to your workspaces", which is `/`: when one of yours was deleted it shows the list. While you are in it and it happens: the same page, at once |
| A settings page for admins, opened by someone else | the not-found page; when you stop being an admin the pages go away at once |
| Something went wrong in the server (`internal`, `unavailable`) | below the sentence the number of the request (`request-number`), with which whoever runs the server finds the line in the log ([log](log.md)): in a toast, in a dialog, on a page that could not load, and below "Not sent.". Such a page says "That didn’t work. Try again." and nothing of the connection, for the server did answer. No number with a refusal, which says why, nor with a full disk, nor when no answer came |
| Unknown address | main area (or a plain page when signed out): "This page doesn't exist", why, "Go to your messages". On a phone the header has the back arrow and the workspace's name |
| The address of a file, opened as a page | signed out: `/login`, and after it the file. Gone, or in a conversation that you are not in: the not-found page with "That file is gone". Never JSON |
| A screen crashes, or a part of it does not load | an error boundary per pane: "Something broke here", "Try again"; its header and the other panes go on. "Try again" asks for the part again, and for what the server had answered, and does not reload the page. The sidebar is a pane too |
| A binary built without the web app | the server's own page: `<title>moot</title>`, the mark, "The web app is not in this build", "Run `npm ci && npm run build` in `crates/moot-web/ui`, then build moot again.", "The API and the CLI work." System font, `color-scheme: light dark`, text column 480 px, no script |

### 5.15 Your workspaces, `/`

A card as in 5.1: the mark, "Your workspaces", and a row for each of `account.show`: its name, below it its address, bold and a
pill as in the switcher, and a chevron. A press opens it. One that was deleted stays in the list until it is gone or back: `--text-dim`, with who
did it and until when it can come back, and it opens nothing. Where to go is decided once, when the page opens: later answers only
change what the list says. Below them "New workspace" and "Server settings" for a server admin, and "Signed in as Sanne de Vries. Sign out".

It shows only when there is something to choose: more than one, and none that this browser had before. So one sees it right after
signing in. A deleted one is nothing to choose, and nobody is sent there. But when it is the one that this browser had last, the list shows
too. And whoever comes from "There's no workspace here for you" reads there what happened, whichever of theirs was deleted. **In no workspace,** or in deleted ones only, which then stand in it: "You’re in no workspace", "Ask somebody for an invite." and "Sign out"; for a server admin "Make
a workspace, or ask somebody for an invite.", "New workspace", and "Server settings", where a deleted one can be restored.

### 5.16 Allow, `/account/allow`

A card as those of [5.1](#51-signed-out-pages), with the menu of nothing: whoever comes here came from a program and goes back to it. It calls
`allow.show`, and `allow.answer` for each button.

```
laptop asks: Create a webhook

  In Stroopwafel Software
  “Deploys”, into #deploys

Asked 1 minute ago from the command line, from 203.0.113.9.
laptop is an access token of yours, made on 3 December.
Did you not ask for this? Then say no, and revoke it.

                                    [ No ]  [ Allow ]
```

- **The title is the server's first line of the row.** Below it, in a frame of its own, stand the workspace and the lines. What somebody wrote is between
  quotes there, and wraps. The name of the token is `--text` 600 in the sentence and cut at 40 characters with "…": a name never looks like a button or a sentence of moot.
- **No has the focus,** so Enter presses it. Allow is the primary button. On a phone they stand side by side at the bottom of the card, each half of the width.
- Allow opens the browser's window for the passkey, each time. With the login provider the button says "Sign in with {Stroopwafel ID}", goes there
  and comes back, and then says Allow.
- With an answer that has a secret in it, and asked over MCP, one line more says that the agent will see it.
- "revoke it" is a link to the access tokens of that workspace, or to those of the server.
- "Allow" of `passkey.create`, `provider.connect` and `push.subscribe` goes on in the same card, with one button in the place of Allow: it does what the one in Account or Notifications does. No stays, also when this device cannot do it; on a phone the two stand below each other there, the primary one first. A line above them says that yes was heard.

| State | Shows |
|---|---|
| loading | the card with a skeleton |
| nothing to show a passkey with | Make a passkey first, with the button "Make a passkey". Then the question again |
| done, refused, no | a title and one sentence, no button |
| changed | a notice (warn) above the lines, which are the new ones. Allow is there again, and No has the focus. The buttons and the notice are both in view; where not both have room, the notice |
| over, or somebody else's | the title "This question is over." and one sentence. In both cases also who is signed in, and the way out: signing in as somebody else comes back to the question |
| not loaded | says so, with "Try again" |

## 6. Conversation behaviour

**Order and grouping.** Oldest at the top, newest at the bottom. A message joins the one above when it has the same author, the same day,
is less than 5 minutes after that message, and nothing sits between them (day line, unread line, placeholder). First of a group: 8 px above, 2 below, avatar 36, name, time.
Joined: 2 px above and below, no avatar; its time shows in the avatar column on hover (`small`, right aligned, without AM or PM: "10:24").

**Times.** `09:20` in the browser's own 12 or 24 hour form, always local. The full date and time is the tooltip. In search and thread rows from another day: `2 March, 09:20`. Only the clock follows
the browser: dates are always written by `lib/format` as here, and never break over two lines. The screenshots run in `en-US`, so their times read `9:20 AM`.

**Day line.** Before the first message of each local day: Today, Yesterday, `Monday, 2 March`, and with the year when it is another one. It updates at midnight.

**Unread line.** "New" in `--link` between two `--accent` hairlines, above the first message after your read mark. It is set when the conversation opens and
stays until you leave it, so it never moves under your eyes. A message that arrives while you are away from the window puts it there too. Your own message never gets it. If it falls on a day line, the
two become one: `Today · New`.

**Opening.** Nothing unread: at the bottom. Unread that fits on the screen: at the bottom. More: the unread line a quarter from the top (`message.list` around the read mark). A change of a message that was left open comes before the line: the list is at it, and the pill says how many are new. With `?m=`: that message in the middle with a 1.6 s `--selected` flash. A `?m=` that no longer exists: at the bottom, with a toast.

**Read mark.** `channel.mark_read` goes out when the newest message is on screen in a visible, focused window; at most once a second. The mark is the newest message of the channel, replies included. After a `reset` it waits until the list has been read again; a list that does not come is asked for again after 3 seconds. Esc in a conversation marks it read and goes to the bottom.

**Scrolling.** At the bottom (within 40 px) new messages keep you there. Anywhere else nothing moves: older pages load 400 px before the top and keep what you read in place. More than 400 px up, the pill "Jump to latest" floats 16 px above the composer; with new messages it says "3 new messages"; in a channel that opened at the unread line that is all that is unread, until you have been at the bottom. It is also there closer to the bottom when a new message came in below, and as long as newer pages are missing. Sending always goes to the bottom. After jumping to an old message newer pages load downward the same way. The last of them does not take you to the bottom. A page that does not come is asked for again after 3 seconds while you are near that end. The first and the last 8 px of the list fade, so that neither the header nor the composer cuts a line in half. The first loaded message shows once the one before it is there: only then is it known whether it joins that one or starts a day.

**Threads.** A root shows `◍◍ 4 replies  Last reply at 09:41` (up to 3 avatars; a button 28 px high; on a phone 44 and as wide as the column). Where that does not fit, "Last reply at" goes and the time stays. Replies are not in the channel. A thread with replies you have not seen that notify you: the text is 600 with an 8 px `--accent` dot, until you open the thread or reload. When you open a channel that has such threads, a pill at the top of the list says "New replies in a thread" (or "in 3 threads"); pressing it opens the first and goes on to the next. It is there as long as there are such threads, also for a reply that comes in while you read the channel. When nothing else is unread in the channel, a reply that is on screen in its thread marks the channel read.

**Edited.** " (edited)" in `small` `--text-faint` after the last word; tooltip with the time, "Edited Thursday, 12 March 2026, 9:24 AM". On the `--selected` flash times and hints are `--text-dim`.

**Deleted.** The message disappears. A root that has replies stays as "This message was deleted." in `--text-faint` italics, no avatar picture (a grey circle), no name, no actions except opening the thread. A read or open thread stays open.

**Reactions.** Chips under the text, 24 px high, 4 px apart, oldest emoji first, wrapping. Phone: 32 px high, at least 44 wide, 4 px apart in a row and 12 between rows, so each has its own 44 px target. On `--surface` with a `--border` line; yours: `--accent-soft`, an `--accent` line, count in `--link`. Press toggles (`message.react`, `message.unreact`), shown at once and undone with a toast if refused. The tooltip names people: "Daan, Priya and you reacted with 🎉" (phone: a long press opens a list, and a name there who that is). A ☺ chip at the end adds one. 20 different ones are the most.

**Mentions.** `@handle` is a chip when the server says it is one (the person's id is in `Message.mentions`; contract, section 6): `--link` on `--accent-soft`, weight 500, 4 px radius and side padding; shows the handle as written, opens the profile, tooltip with the name. Your own: white on `--accent-fill`. `@channel` is a chip that opens nothing. A message that mentions you, `@channel` too: `--accent-soft` behind the whole row and a 2 px `--accent` bar at its left edge; other people's chips in it sit on `--bg`, so they stay readable. `#name` of a channel you may see is a link. Anything else stays plain text. Inside code nothing is a mention.

**Text.** Markdown: bold, italic, strikethrough, code, code blocks, quotes, lists, links, tables. A single line break is a line break. Headings show as a bold line of normal size. `![](…)` shows as a link; nothing is loaded from other servers. A message of 1 to 3 emoji only is 28 px. Long words and addresses break. Right-to-left text follows its own direction (`dir="auto"`).

| Part | Look |
|---|---|
| Paragraphs, lists, quotes | 4 px apart |
| List | bulleted: indent 20 px; numbered: 24 px. A task has a 14 px box with a `--control` line in place of the dot, with a tick when it is done |
| Quote | a 3 px `--border-strong` line at the left, 12 px padding, `--text-dim` |
| Inline code | size `code` on `--code`, 1 px `--border`, radius 4, padding 1 and 4 px. In a dialog the line is `--border-strong`, because in the dark `--code` and the dialog are nearly one colour |
| Code block | size `code` on `--code`, 1 px `--border`, radius 8, padding 8 and 12 px, scrolls sideways, Copy on hover; on a touch screen it always shows, 28 px in its 44 |
| Table | 1 px `--border`, cells 4 and 8 px, header 600, scrolls sideways. A table or a code block that is wider than its place is a Tab stop, so that the arrow keys can scroll it |

**Links.** http, https and mailto only; anything else is plain text. Always underlined, 1 px, 2 px below the text, because colour never stands alone; chips are not. They open in a new tab (`noopener noreferrer`); links to this server open in place. When the text differs from the address, the tooltip shows the address.

**Files.** After the text, in the order they were added, also one that had to be tried again. The browser sends the width and height of a picture with the upload. On a phone nothing is wider than the text column.

| Kind | Look |
|---|---|
| One picture | its shape, at most 400 × 320, 8 px radius, 1 px border; the space is reserved from its width and height, `--hover` until it loads; opens the viewer. Never under 80 px on a side (then cropped). Size not known: a box of 400 × 320, fitted inside |
| Several pictures | squares of 160 px, cropped, 4 px apart, wrapping; in a narrow column two side by side |
| Video | the browser's player in a box of 400 × 225, black behind; nothing preloaded but its length. One that plays goes on while one scrolls away, and so does a sound |
| Sound | the browser's player, 400 px wide |
| PDF, others | a card up to 360 × 56: type icon (image for pictures, play for video and sound, doc for all else), name (cut in the middle: the ending stays, and stands right behind the dots), size, Download on hover. A press downloads it; a PDF opens in a new tab |
| Could not load | in the room of the picture or the player, so that no line moves: type icon, name, "Can’t show this file". When the connection is back it is asked for once more |

⋯ on a file, on hover, at the corner of a picture or a video and at the end of the rest: Download, Delete file (`file.delete`; uploader or admin; asks).
On a touch screen it is always there, but not on a picture: there the viewer has both.

**Typing.** `typing.start` at most every 3 s while the text in the channel's composer changes. Shown for 5 s after the last one, never your own: "Priya is typing…", "Priya and Daan are typing…", "Several people are typing…". A name that has no room is cut by itself: the other one and the rest of the line stay. The thread composer does not send it.

**Presence.** `presence.set` `active` at the start and on a key, a pointer or focus, at most once a minute; `away` when the tab is hidden or closed. The server makes a person away 10 minutes after the last `active` (contract, Presence). No setting.

**Notifications.** A pill shows `mention_count`: messages that name you or say `@channel`, every message in a direct message, and replies in threads you are in. The level "Every message" adds pushes, not pills. A channel on Nothing shows neither pill nor bold. Who gets a push, and when, is the server's decision (contract, section 6); the service worker shows every push it gets.
Title: "Daan in #website" or "Daan"; body: the text without Markdown, 140 characters; pressing it opens the message. No pop-up inside the app and no sound.

**Sending.** Enter puts the message in the list at once and empties the box. The server's answer or its event, whichever is first, takes its place without a move.

| State | Look |
|---|---|
| Sent within 400 ms | nothing to see |
| Slower | its text in `--text-dim` |
| No connection, refused, or 15 s without an answer | normal text, and below it `--danger` "Not sent." with "Try again" and "Delete" |

Order never changes afterwards. "Try again" sends the same nonce, so a message cannot arrive twice. Who has left the conversation is told too: its row in the sidebar has the warning icon for as long as one is there, and at the moment that it fails an error toast says "Message not sent in #general." with "Open", one for each conversation or thread. No toast where the message itself says it. Unsent messages (text, file ids, nonce) are kept in the browser and are back as "Not sent." after a reload.

Messages go out one after the other, so that none overtakes another. When one gets no answer, those that wait behind it say "Not sent." too; when one is refused, the next goes on. "Delete" does not ask. Those that are not sent stand below all others, also where the list is missing: then they are below the skeleton, or below "Can't load these messages", and sending one asks for the list again. What the server has taken stays there too, as sent, until the list comes. Who writes while reading old messages sees it at once, after those that are loaded, and then the newest ones come in place of the old ones, whatever else was on its way. When those do not come, they are asked for again every 3 seconds while one is at the end.

**Other optimistic changes.** Reactions, read marks, notify level, joining. Everything else waits for the server with a loading button.

## 7. Keyboard and accessibility

`Mod` is ⌘ on Apple systems and Ctrl elsewhere.

| Keys | Does |
|---|---|
| Mod+K | jump to a conversation or an action |
| Mod+F | search messages; again: the browser's search |
| Mod+Shift+K | new message |
| Alt+Up, Alt+Down | previous, next conversation |
| Alt+Shift+Up, Alt+Shift+Down | previous, next unread one; after the last one comes the first |
| Mod+/ | keyboard shortcuts |
| F6, Shift+F6 | next, previous area: sidebar, conversation, composer, pane. While a toast shows: the toast, on its action when it has one, and again: back to where you were |
| Esc | closes the top layer, and a tooltip along with it; then an edit; then the pane; then marks the conversation read and goes to the newest message |
| Enter, Shift+Enter | send, new line |
| Mod+B, Mod+I | bold, italic |
| Up (empty box) | edit your last message |
| On a message: Up, Down · E · R · T · Delete | move · edit · react · reply in thread · delete (asks) |

The dialog "Keyboard shortcuts" lists those that are built, by place: Everywhere, In the message box, On a message. The list is `app/keys.ts`. The keys that work everywhere do nothing while a dialog or a menu is open.
F6 goes to the selected row of the sidebar, to a message, to the text of the composer, and to the pane as a whole. Alt+Up and Alt+Down stop at the first and the last conversation; from a page without one they go to the last and the first.

**Focus.** Tab order: "Skip to the conversation" link (visible on focus), sidebar, header, messages, composer, pane. The sidebar list, the message list, menus and grids are one stop each, and the stop in the messages is one that is on the screen, so that nothing scrolls: the one that the list opened at, such as the first new one, or else the lowest; arrows move inside, and in the sidebar Home and End too. Of the names, links and reactions in the messages Tab stops only at those of the message that has the focus in it. The link is only there with a conversation, and not on a phone. Opening a conversation or a thread focuses its composer (not on touch screens), and so do "Join channel", "Jump to latest" and the buttons of a message that was not sent. An address that gives way to another, as a channel's name does to its id, takes the focus from nothing. Closing a pane focuses the message it came from, or the button that opened it. A reaction chip that goes away with the focus gives it to the next chip, or else to its message; a press with the mouse on a chip leaves the cursor in the message box. When the window crosses to another layout and what had the focus is gone, the page gets it. Every page has one first-level heading, or the title of its empty state is it; without a title of its own its `main` has the workspace's name. A toast is no heading. A page that does not start in a field takes the focus as a whole, without a ring: it would be lost with what was pressed. The message with focus shows its toolbar and a ring drawn 2 px inside the row. Page Up, Page Down, Space, Home and End scroll the messages, and the focus comes along to the nearest message that is on the screen then. Esc takes it along to the newest one, also from "Jump to latest", and when that one has to be loaded first. While a dialog is open the page behind it is inert, all but the toasts; a press beside a confirmation leaves the focus where it was. **Toasts** are not in the Tab order of the page. F6 gives the focus to the button of the newest one, or to the toast itself, with a ring around it, when it has no button; Tab goes on to the older ones. F6 and Esc lead back to where one was, and from the toolbar of a message, which goes with the focus, to that message. While the focus is there no toast goes away by itself. Esc closes the toast, and nothing behind it.

**Names and roles.**

| Thing | Role and name |
|---|---|
| Areas | `nav` "Channels and direct messages", `main` "#general", `aside` "Thread in #general", "People in #general", "Profile" |
| People button of a channel | "11 people", `aria-expanded`; on a phone, where it is the name: "general, 11 people" |
| Sidebar row | link "website, 1 new for you", "deploys, unread", "general, 1 message not sent", "Daan Visser, active"; `aria-current="page"` |
| Message list | `role="log"`, `aria-live="off"`, "Messages in #general", "Messages with Daan Visser" |
| Message | `role="article"`, "Daan Visser, 09:20" |
| Avatar and author of a message | desktop: the name is the button "Daan Visser", the avatar is pressable but hidden from screen readers and Tab; phone: the avatar is the button "Daan Visser". Tab stops there only in the message that has the focus in it |
| Composer | `role="group"`, "Message #general", "Reply in thread"; its buttons in a thread say so ("Send to thread", "Mention someone in thread") |
| Reaction | button, `aria-pressed`, "👍 4, you reacted" |
| Icon buttons in a row | name what they act on: "React to Daan's message", "Reply in thread to Daan's message" |
| Day and unread lines | `role="separator"` with the label |

**Live regions.** One polite region says new messages by others in the open conversation: "Daan Visser: can you check the numbers" (200 characters at most); three or more within half a second: "5 new messages". An assertive one says errors ("Message not sent", unless a toast says it) and "Connection lost", "Connected". Older pages are never announced.

**Also.** Colour never stands alone: unread is bold, errors have text, presence has a name. Works at 200% zoom (it becomes the phone layout). `forced-colors`: borders and the ring stay visible. There a ground of our own is gone, so what is on, chosen or done also has an edge or one of the system's colours. Desktop targets are at least 24 × 24 px (an author's name and the channel link in a pane's header get padding). No text is under 11 px.

## 8. Wording

Sentence case, no exclamation marks, no "please", no "oops". "you", never "the user". Curly quotes and "…" in one character.
Buttons say what they do; a confirmation's button repeats its verb (Delete, Leave, Revoke), next to Cancel. An error says what happened, then what to do. `{x}` is filled in. A message that comes from the server is shown as it is; the server uses the texts of this table.

A command for the server that a page shows, `moot setup-link` or `moot sign-in-link`, has `--url {https://chat.example.com}` in it when
the page is not at `localhost`: without it the link can be one for `localhost`, and so the passkey. With an address in it, it has 4 px
above and below. A command that ends a text has no full stop after it.

**Words.** channel, direct message (sidebar title), message, thread, reply, handle, workspace, people (not users, members), admin,
server admin, passkey, sign-in link, account (what is the same everywhere; not for a person in one workspace), sign in, sign out,
archive, access token, incoming webhook, outgoing webhook.

| Where | Text |
|---|---|
| **Buttons** | Sign in with a passkey · Make a passkey · Sign in with {Stroopwafel ID} · Connect · Disconnect · Go to {Stroopwafel ID} · Not on this device · Use passkey · Join · Create workspace · Send · Save · Save changes · Cancel · Delete · Try again · Try now · Reload · Copy / Copied · Done · Create channel · Join channel · Add people · Invite people · Create link · Message · Open · Add |
| Setup title, line | Set up moot · Name your first workspace and make your account. The address can’t be changed later. |
| Setup, no token | Native: Open the setup link · Run `moot setup-link` on the server and open the link it prints. If you already have the key from that link, you can use it instead. Cloudflare: Set up moot · Did you enter a setup key when you deployed? Use it here. If not, make one first. · No setup key yet? Make one: 1. Open the [key page](https://helico-tech.github.io/moot/key). It makes the key in your browser and sends nothing. 2. Choose Make setup key, then Copy Worker secret. 3. In Cloudflare, open this Worker, then Settings, then Variables and Secrets. Add a secret named `MOOT_SETUP_KEY`, paste the key and press Deploy. 4. Come back here and press Use a setup key. Unknown host: Use the setup key from your deployment, or open the link from the server. All: Use a setup key. |
| Setup, key and retry | Set up moot · Setup key · Cloudflare: Paste the 43-character key you saved as `MOOT_SETUP_KEY`. Cloudflare doesn’t show it again. Lost it? Go back and make a new one. On retry: Make a new one (a link back to Setup). Native: Paste the 43 characters after # in the setup link. Lost the link? Make a new one on the server. On a missing or incomplete key, start with: Enter the setup key. On a refused key, start with: That setup key didn’t work. On key entry: Continue · Back |
| Setup, bad token | This setup link doesn’t work · Native: Run `moot setup-link` on the server. Open the new link it prints. Cloudflare: Reload this page and press Use a setup key. Unknown host: Ask whoever runs the server for new setup instructions. |
| Setup, already done | moot is already set up · Sign in |
| Passkey hint, on Setup and Invite | You sign in with your finger, your face or a PIN. There is no password. · With a login provider: With a passkey you sign in with your finger, your face or a PIN. There is no password. |
| Sign in | Sign in to moot |
| Sign in, below the button | No passkey on this device? On a device where you are signed in, open Settings, Account, and press Add a device. Lost them all? Ask a server admin for a sign-in link. If you run this server: `moot sign-in-link <handle>` New here? Ask for an invite. |
| The demo | Look around as · {Sanne de Vries}, {owner} · This is a made-up team. Nothing you do here is kept. |
| While the browser asks | Look at your browser… |
| No passkey was used | No passkey was used. Try again, or see below. (in "Use your passkey again", with nothing below: No passkey was used. Try again.) (making one: No passkey was made. Try again.) |
| It has one already | This device already has a passkey for you. |
| Passkey, refused (the server) | moot does not know this passkey. It may have been removed, or made at another address. · That took too long. Try again. · That passkey did not work. Try again. · Passkeys do not work at this address. Open moot at {https://chat.example.com}. Whoever runs it sets the address with MOOT_URL. |
| Another address | Passkeys do not work at this address · Open moot at {https://chat.example.com}. Whoever runs it sets the address with MOOT_URL. |
| No HTTPS | moot needs HTTPS here · You sign in with a passkey, and browsers allow that only on a secure address with a name. On the computer that runs moot, open http://localhost:{8484}. For everybody else, put HTTPS in front of it. · How to do that (a link to the README) |
| Old browser | This browser can’t use passkeys · Update it, or open moot in a new Chrome, Edge, Firefox or Safari. |
| Sign-in link | Sign in on this device · This link works once, and only for a short time. · Sign in on this device (the button) |
| Sign-in link, then | You’re signed in, {Sanne} · Make a passkey, so that you can sign in here again. (Not on this device: when it is not yours.) |
| Sign-in link, ended | This link doesn’t work any more · A sign-in link works once, and only for a short time. Make a new one where you are signed in, or ask a server admin. · Go to sign in |
| Sign-in link, no token | Cloudflare: Sign in with a rescue key · For a server admin who lost their passkey. Anyone else: ask a server admin for a sign-in link. · 1. Open the [key page](https://helico-tech.github.io/moot/key). It makes the key in your browser and sends nothing. 2. Type your handle and press Make rescue key. You have 10 minutes from now. 3. In Cloudflare, open this Worker, then Settings, then Variables and Secrets. Add a secret named `MOOT_RESCUE_KEY`. Paste the long text from Copy Worker secret and press Deploy. 4. Press Copy key for moot and paste the rescue key below. It works once. · Go to sign in. Native: Sign in on this device · Run this server? Run `moot sign-in-link <handle>` on the server and open the link it prints. · Don’t run this server? Ask a server admin for a sign-in link. Both: Rescue key · Sign in on this device (the button) |
| Rescue key, hint and error | Cloudflare: Use Copy key for moot, or paste only the 43 characters after the last colon in the Worker secret. Native: Paste the 43 characters after # in the sign-in link. On a missing or incomplete key, start with: Enter the rescue key. On a refused key, start with: That rescue key didn’t work. End with: Check it or make a new one. |
| Rescue key, deployment | Running version. It changes after you deploy. · `{version ID}` (on its own line, including after an error) |
| Passkey again | Use your passkey again · So that nobody else can do this while you are away from your screen. |
| Login provider again | Sign in with {Stroopwafel ID} again · So that nobody else can do this while you are away from your screen. You come back to this page. Then do it once more. |
| Login provider, did not work | You did not sign in with {Stroopwafel ID}. · That took too long. Try again. · Signing in with {Stroopwafel ID} did not work. Try again. · moot can’t reach {Stroopwafel ID} right now. Try again later. |
| Login provider, nobody here | Your account at {Stroopwafel ID} is not connected with an account here. Do you have a passkey? Sign in with it, and connect {Stroopwafel ID} in Settings, Account. |
| Login provider, connecting | Your account at {Stroopwafel ID} is connected with another account here. |
| Login provider, again | That is not the account at {Stroopwafel ID} that you are connected with. · {Stroopwafel ID} did not say that you signed in there just now. Ask a server admin for a sign-in link, and make a passkey. |
| Login provider, in Account | Sign in with {Stroopwafel ID} · Connect your account there, and you can sign in with it too. · Your account is connected. · To disconnect it, make a passkey first. Without one you could not get back in. |
| Login provider, disconnect | Disconnect {Stroopwafel ID}? · You can’t sign in with it any more, and you are signed out everywhere but here. Your unused sign-in links and your access tokens of the server stop working too. Access tokens of a workspace go on working. Look at them in each workspace. · Disconnect |
| Your workspaces | Your workspaces · Signed in as {Sanne de Vries}. · Sign out |
| In no workspace | You’re in no workspace · Ask somebody for an invite. (a server admin: Make a workspace, or ask somebody for an invite.) |
| A deleted workspace, in your list | {Canal Rowing Club} was deleted by @{sanne}. A server admin can restore it until {10 January}. |
| Workspace not found | There’s no workspace here for you · The address may be wrong, you were taken out of it, or it was deleted. · Go to your workspaces |
| Something new elsewhere, for screen readers | {Stroopwafel Software}, something new in another workspace |
| New workspace | New workspace · Name · Address · You’ll be its owner. Invite people from there. The address can’t be changed later. |
| Delete a workspace | Delete {Canal Rowing Club}? · Its {12} people can’t open it any more, and they see that you deleted it. For 14 days a server admin can restore it. After that its messages and files are gone for good. (one: Its 1 person can’t open it any more, and sees that you deleted it. Only you in it, or nobody: Nobody can open it any more.) · Delete |
| Deleted workspaces | Deleted · /{canal-rowing} · Deleted by @{sanne} · Gone on {10 January} · Restore · {Canal Rowing Club} is back. |
| Too many workspaces, a deleted one (the server) | There are already 32 workspaces. Delete one first. · A workspace that was deleted still has this address. Restore it, or pick another one. · This workspace is still closing. Try again. · The data of /{canal-rowing} is not there any more. |
| Address, field errors | Enter an address. · Use small letters, numbers and dashes. · Start with a letter, and end with a letter or a number. · Use {2} to {32} characters. · moot needs this address itself. Choose another. · There is already a workspace at this address. |
| Add a device | Add a device · Open this link on the other device. It signs you in there once, within one hour. · Send it only to yourself: whoever opens it is you. |
| Sign-in link for somebody | Make a sign-in link for {Noor el Amrani}? · Whoever opens it is signed in as {Noor}, in every workspace {Noor} is in. Give it to {Noor} and nobody else. It works once, for one hour. It stops when you sign out. · Create link · then: Sign-in link for {Noor el Amrani} · It works once, for one hour. Whoever opens it is signed in as {Noor}. · Give it to {Noor} and nobody else. |
| No passkey that works here | Make a passkey, so that you can sign in here again. |
| Rename a passkey | Rename this passkey · Name |
| Remove a passkey | Remove “{Safari on iPhone}”? · You can’t sign in with it any more, and you are signed out everywhere but here. Your unused sign-in links and your access tokens of the server stop working too. Access tokens of a workspace go on working. Look at them in each workspace. |
| Where you are signed in, below the rows | Access tokens go on working. Look at them in each workspace, and at those of the server. (the last four words are a link) |
| The last passkey | This is your last passkey here. Add another one first. |
| Handle, in Account | You are @{sanne} in all your workspaces. |
| Server admin | Make {Daan Visser} a server admin? · Server admins make and delete workspaces, and make sign-in links. With such a link one can sign in as anybody here. · Take server admin away from {Daan Visser}? · Every sign-in link that nobody has used yet stops working. Make new ones. · Take away · Make someone else a server admin first. (the server) · Only a server admin can do this. (the server) |
| Invite, below the form | Already have an account? Sign in |
| Too many tries | Too many tries. Wait {2 minutes} and try again. |
| Signed out | You were signed out. Sign in to go on. |
| Server health | How it is · All is well. · Copy for a bug report · Last problems · Warnings and errors since moot started. Look up the number shown under an error. · Request number · Filter · No problems yet. · No problem with this number. · Show older problems |
| Log more for a while | With http=debug the log says what is asked and when, and not by whom. No level shows what people write. · You can only add to what the settings log. A restart ends the change. · Log level · Count a request as slow after · How long · Log more · Changed by account {1} until {2 March, 09:20}. · End now |
| Not set up | This server isn’t set up yet · Native: Run `moot setup-link` on the server, and open the link it prints. If you already have a setup key, you can use it instead. Cloudflare: Set up moot to create the first account. Both: Set up moot. |
| Invite, with an account | You’re signed in as {Sanne de Vries}. · Join · Not you? Sign out |
| Invite, taken out | You were taken out of this workspace. Ask an admin to let you back in. |
| Invite | Join {workspace} · {Daan Visser} invited you to the team chat. |
| Invite, no token | Open the invite link · It is in the message that somebody sent you. Ask them for a new one if it is gone. |
| Invite ended | This invite has expired · This invite was already used · This invite was cancelled · This invite link doesn’t work (it never was one) · Ask the person who sent it for a new one. |
| Invite, not loaded | Can’t open this invite · That didn’t work. Try again. (the button: Try again) |
| Already signed in | You’re already in {Stroopwafel Software} · You’re signed in as {Sanne de Vries}. · Open moot |
| Field errors | Enter a name. · Enter a name for the workspace. (Setup) · Enter a handle. · That handle is taken. (on Invite also: If it is yours, sign in.) · You changed your handle 5 times this month. Take an old one back, or wait until {10 January}. · Use letters, numbers, dots, dashes and underscores. · Start with a letter, and end with a letter or a number. · Use at most {300} characters. · There is already a channel called #{website}. · Use letters, numbers, dashes and underscores. · Start with a letter or a number. · Use at least one letter. · Pick at least one person. · Pick a channel. |
| Channel of a webhook | Channel name (the placeholder) · Where its messages go. (the hint) · No channel called “{zzz}” |
| Webhooks | With an incoming webhook another tool posts into a channel. With an outgoing one moot sends what happens in public channels to an address. (above them) · New webhook · Incoming webhook · Outgoing webhook · In a private channel (one that you are not in) · Can’t load the webhooks |
| New incoming webhook | New incoming webhook · Name · Channel · Create · To try it, run this: `curl …` · Keep this address secret: whoever has it can post. There is no signature to check. |
| New outgoing webhook | New outgoing webhook · Address · It gets everything that happens in public channels. · Name (optional) · Create · Signing secret · With it, the program at that address checks that an event is from moot. Give a library for Standard Webhooks this secret, the body as it came, and three headers: `webhook-id` `webhook-timestamp` `webhook-signature` (on a line of their own) · What Standard Webhooks is (a link) · Enter an address. · Enter an address that starts with https:// or http://. (the server) · Only an admin of this workspace who is a server admin too can send to an address in the server’s own network. (the server) · moot can’t send to an address that starts with 169.254 or fe80. Use another one. (the server) |
| Handle hint | People use it to mention you: @{sanne} (while the field is empty: People use it to mention you.) · Missing on Setup: Enter a handle. People use it to mention you. |
| Topic | Topic (optional) · What is this channel for? (the hint) |
| Private hint | Only people you add can find and read it. |
| Composer | Message #{general} · Message {Daan Visser} · Reply… |
| Start of a channel | #{website} · This is the start of #{website}. |
| Start of a direct message | {Daan Visser} (notes to yourself: {Sanne de Vries} (you)) · This is the start of your messages with {Daan Visser}. Only you two can read them. (more people: Only the people here can read them. With a bot: Admins can read what a bot can read. Of notes to yourself: These are your notes. Only you can read them.) |
| `@channel` in the list | @channel · Everyone in #{general} |
| Somebody else in the list, and the button | not in this channel, not in this conversation · Mention someone |
| Bot picked for a private channel or a new message | Admins can read what a bot can read. |
| Not joined | You’re looking at #{design}. · Join channel · Join channel to reply (in a thread) |
| Archived | This channel is archived. Nobody can write here. · Bring it back |
| No access, not found | There’s nothing here for you · This conversation doesn’t exist, or you’re not in it. · Go to your messages |
| Page not found | This page doesn’t exist · The address may be wrong, or the page has moved. · Go to your messages |
| File gone, opened by its address | That file is gone · It was deleted, or you’re not in its conversation. · Go to your messages |
| Signed in for a file that the browser saves | You’re signed in · Your file is on its way. · Go to your messages |
| Messages failed | Can’t load these messages · Check your connection and try again. |
| Boot failed | Can’t load your messages · moot didn’t answer. Check your connection and try again. |
| Crash | Something broke here · Try again. If it keeps happening, reload the page. |
| Reconnecting | Reconnecting… · Can’t reach moot. Trying again in {8} s. |
| Updated | moot was updated. · Reload |
| Not sent | Not sent. · Try again · Delete · elsewhere: Message not sent in #{general}. {2} messages not sent in #{general}. Message not sent to {Daan Visser}. · Open |
| In the list | Today · Yesterday · New · (edited) · {4} replies, 1 reply · Last reply at {09:41}, Last reply {2 March, 09:20} · Jump to latest · {3} new messages, 1 new message · New replies in a thread, New replies in {3} threads |
| Thread | Thread · {4} replies · No replies yet · Can’t load this thread |
| Under the composer | {Priya} is typing… · {Priya} and {Daan} are typing… · Several people are typing… · Shift+Enter for a new line · Waiting for the upload. Esc to cancel · {120} characters left · {35} characters too long |
| Presence, tags | Active · Away · Bot · Admin · Owner · Private · Archived · Deactivated |
| Deactivated person’s messages | {Noor el Amrani} can’t read messages any more. |
| New message | New message · To · Name or handle (the placeholder) · Cancel · Open · You’re in it already. · {Noor el Amrani} is deactivated. · Nobody else is here yet. · {Sanne de Vries} (you) · At most 8 people can be in it, you included. (the server) |
| Sidebar | Channels · Direct messages · Show {12} more |
| Invite people | The link works for {7} days (one: 1 day) · For {10} people (one: 1 person) · Enter a number from 1 to 30. · Enter a number from 1 to 100. · Create link |
| Invite made | Anyone with this link can join until {31 December}, {10 people} at most. It is shown only once. (one: 1 person at most) · Done |
| Invite, too many or not found (the server) | There are already 100 open invites. Revoke one first. · That invite doesn’t exist. · days is 1 to 30. · max_uses is 1 to 100. |
| Invite on this computer only | This link works only on this computer. Give moot an address with HTTPS that others can open, then make a new link. Below it the link "Run it for your team", to that part of the README |
| Upload | {photo.png} is too big. The limit is {50 MB}. · {notes.txt} is empty. · Upload failed. · You can add 10 files at a time. {2} were left out. (one: 1 was left out.) · You can add files, but no folders. · Drop files to add them to #{general}. Drop files to add them to your message. Drop files to add them to your reply. · The server’s disk is full. Ask the person who runs it to make room. |
| Deleted | This message was deleted. |
| Message link gone (and the server) | That message is gone. |
| Message refused (the server) | Write something first. · Use at most {8000} characters. |
| Delete message | Delete this message? · It goes away for everyone. |
| Delete file | Delete {plan.pdf}? · It goes away for everyone. |
| Files of a message | Open {photo.png} · More about {plan.pdf} · Download · Delete file · Can’t show this file |
| Image viewer | Picture before · Next picture · {2} of {4} (its tooltips, and on a phone the count) |
| File refused (the server) | That file is gone. · Only an admin can do this, or the person who uploaded it. · This is somebody’s picture. Change it in their profile. |
| Add a bot to #general | Add a bot · Bots · Pick at least one bot. · No bot matches “{x}” · You picked every bot. |
| Add people to a private channel | They can then read all {1,240} messages in #{money}. (one: They can then read the one message in #{money}. None: They can then read what is written in #{money}.) |
| Remove a person | Remove {Lee} from #{money}? · They can come back only when someone adds them. (the bot of a webhook, also from a public channel; the server) Its webhook stops until somebody adds the bot again. |
| Leave private channel | Leave #{money}? · You can come back only when someone adds you. (the last one in it: Nobody else is in it. Once you leave, nobody can read it any more.) |
| Left | You left #{random}. · Undo |
| Removed | You’re no longer in #{money}. |
| Archive | Archive #{website}? · Nobody can write in it any more. Everyone can still read and search it. |
| Search start | Search messages · Words in any channel you can read. Results are newest first. |
| Search none | Nothing found for “{invoice}” · Try fewer or other words. · Search everywhere |
| Search filters | In: any channel, From: anyone, When: any time · Any channel · Anyone · Any time, Last 7 days, Last 30 days, Last year, Between two days · From, To (the two days) · Find a channel or person, Find someone (the placeholders) · Nothing has that name, Nobody has that name |
| Search failed | Can’t load the results · Check your connection and try again. · Can’t load more (below what is there) |
| Search refused (the server) | Search for at least one letter or number. · Use at most {200} characters. |
| Channels | Channels · New channel · Find a channel (the placeholder) · Show archived · Joined · {12 people} |
| Channels none | No channel matches “{x}” |
| Channels failed | Can’t load the channels · Check your connection and try again. |
| Emoji none | No emoji for “{x}” |
| Emoji failed | Can’t load the emoji · Try again |
| Reactions | {Daan}, {Priya} and you reacted with {🎉} (only you: You reacted with {🎉}) · and {3} others (tooltip, after ten names) · Search emoji · Recent · Another emoji (phone) |
| Reaction refused (the server) | Use one emoji. · A message can have 20 different emoji. |
| People none | Nobody matches “{x}” · Everyone is already in #{general}. · {Daan Visser} is already in #{money}. · {Daan Visser} is already picked. · You picked everyone. |
| People failed | Can’t load these people · Check your connection and try again. |
| Filter of people | Find someone (the placeholder) |
| Person not found, or deactivated (the server, and the profile) | That person doesn’t exist. · {Noor el Amrani} is deactivated. |
| Role too low (the server) | Only an admin can do this. |
| Not for this channel (the server) | Join #{website} first. · #{website} is archived. · Only an admin can do this, or the person who made #{website}. · Only the person who wrote it can do this. · Only an admin can do this, or the person who wrote it. · Everyone starts in #{general}. Nobody can leave it. · Everyone starts in #{general}. It stays open. · This is a direct message. |
| Bell | Notifications · Notify me about · As in my settings {Mentions} (or Every message, or Nothing: what the settings say) · Every message · Mentions · Nothing · Notifications are off on this device. · Turn on notifications · {general}, quiet (its row, for a screen reader) |
| Back arrow of a pane, of a conversation | Back to #{general}, Back to {Daan Visser}, Back to People, Back (from Profile in the settings to one’s own profile) · Back to your conversations, {2} new for you · Back to the search (from a result) |
| Profile page | Change picture · Remove · Status: What you are doing, such as “In the office”. · Save changes · On this device · Theme · Set a status (your menu) · Edit profile (your own profile) |
| Picture refused (the page, the server) | That picture can’t be opened. Use a PNG, JPEG, GIF or WebP picture. · Use a PNG, JPEG, GIF or WebP picture. · That picture is too big. The limit is 2 MB. · Give a picture, or take it away. Not both. |
| Somebody else’s profile (the server) | Only they can change this. |
| Workspace page | Save changes · To delete this workspace, go to Server settings. (a server admin; the last two words are a link) · Only a server admin can delete this workspace. (everybody else) · moot {1.4.2} · Documentation |
| Push off / on | Show notifications on this device, even when moot is closed. |
| Push off everywhere | On all my devices · Turn off on all my devices · You get no more notifications from {Stroopwafel Software}. (the toast) · Notifications were turned off on all your devices. (the server, to a browser that still had them on) |
| Push blocked | Your browser blocks notifications from moot. Allow them in the browser’s site settings. · on an iPhone or iPad: Notifications from moot are turned off on this device. Turn them on in the Settings app, under Notifications, moot. |
| Push on iPhone | To get notifications on this device, add moot to your Home Screen: Share, then Add to Home Screen. Then open it there and turn them on. |
| Push, a browser without it · failed | This browser can’t show notifications from moot. · Can’t turn on notifications on this device. Try again. |
| What a token may do | What it may do · Read: Read what a member can read · Write: Also write messages, and change what is yours · Manage: Do everything that you may do. For the big things it still asks you (that of a bot has the first two: Also write messages, and change what is its own) · Manage for {7} days. After that it can still write. (one: 1 day) · Enter a number from 1 to 90. (in the lists) Read · Write · Manage until {3 January} |
| Token that may not (the server) | This token may not do that. Make one that can: {https://chat.example.com/stroopwafel/settings/tokens} (at the server: {https://chat.example.com/account/tokens}) · (a bot’s) This token may not do that. An admin makes another one under Settings, Bots. |
| Asking first (the server) | {Delete a message for everyone}? Nothing happened yet. Send sure when you mean it. (on the command line: Add --sure when you mean it.) · (in a terminal) {Delete a message for everyone}? · In {Stroopwafel Software}. · Go on? [y/N] · Nothing happened. |
| Tokens none | No tokens yet · A token lets the command line, a script or an agent act as you. (With tokens, above them, and: For {Stroopwafel Software} only.) |
| Token never used | Not used yet |
| Token that a program works with (in the place of Last used today) | {1,240} calls in the last hour (one: 1 call) |
| Tokens of a workspace, at the end | To look after your account and the server from the command line, make an access token of the server. (the last five words are a link) |
| Tokens of the server | Access tokens of the server (in the navigation: Access tokens) · A token lets the command line or an agent act as you at the server. It opens no workspace. |
| New token of the server | as a new token, and: It opens no workspace. (in the place of For {Stroopwafel Software} only.) · Read: Look at your account, your passkeys and where you are signed in · Write: Also change your handle, and name your passkeys · Manage: Do everything that you may do. For the big things it still asks you (for a server admin: Do everything that you may do, also with workspaces and people. For the big things it still asks you) · On the command line, run this and paste the token: `moot login {https://chat.example.com}` · For an agent, the MCP address: `{https://chat.example.com}/mcp` |
| New token | New access token · Name · What it is for: a computer, a script or an agent. · Create · On the command line, run this and paste the token: `moot login {address}` · For an agent, the MCP address: `{address}/mcp` |
| Copying failed | Press ⌘C, Press Ctrl C, on a touch screen: Hold to copy |
| Palette | Jump to or search · Unread · Recent · Channels and people · Actions · Use the {light} theme · Search messages for “{invoice}” (while the app still starts, when nothing matches: Nothing found for “{zzz}” · Try fewer or other words.) |
| Keyboard shortcuts | Everywhere: Jump to a conversation or an action · New message · Search messages · Previous, next conversation · Previous, next unread conversation · Next, previous area · Close, or go to the newest message · Keyboard shortcuts. In the message box: Send · New line · Bold · Italic · Edit your last message (empty box). On a message: Previous, next message · Edit · React · Reply in thread · Delete |
| For screen readers | {Daan Visser}: {the text} · {5} new messages · Message not sent · Connection lost · Connected · {3} messages found, 1 message found · The newest {20} messages found (there are more) |
| Shown once | Copy it now. You won’t see it again. |
| For one workspace | For {Stroopwafel Software} only. |
| A program needs a yes (the server) | Somebody has to say yes to this in the browser. Open the link, or give it to them. Then send the same again, with question. · Somebody said no to this in the browser. · This question is over. It may have been done: look first, and then ask again without question. · This belongs to another question. · There are already 5 open questions. Answer one, or wait. |
| The same, in a terminal | Say yes in the browser: {link} · You can stop waiting with Ctrl+C. The question stays for 10 minutes. (without a terminal) Then run this: `moot {…} --question {…}` |
| Allow | {laptop} asks: {Create an access token} · In {Stroopwafel Software} · Asked {1 minute} ago {over MCP}, from {203.0.113.9}. (from the command line, over HTTP, in a browser) · {laptop} is an access token of yours, made on {3 December}. · Did you not ask for this? Then say no, and revoke it. (the last two words are a link) · No · Allow · Sign in with {Stroopwafel ID} |
| Allow, asked in a browser | A browser where you are signed in asks: {Make one more passkey} · Did you not ask for this? Then say no, and look where you are signed in. |
| Allow, a secret for an agent | The agent will see the new {token}, and it stays in its conversation. (token, invite link, webhook’s secret, sign-in link) |
| Allow, done | Done. · You can close this page. · {laptop} gets the new {token} now. If it does not, revoke the new token. (an invite: revoke the new link. A webhook: delete the new webhook. A sign-in link: make a new one, and this one stops working.) |
| Allow, refused · no | That didn’t work. (with what the server said) · Nothing happened. · You can close this page. |
| Allow, changed · over | This changed since you looked. Look again. · This question is over. Ask again from where you came. · You’re signed in as {Sanne de Vries} ({@sanne}). Is the question for another account? Sign in with that one. · Not you? Sign out |
| Allow, no passkey yet | Make a passkey first · You have nothing yet to show that it is you. · Make a passkey |
| Allow, what only a browser does | You said yes. One step is left. · Make a passkey · Connect · Show notifications on this device |
| Allow, not loaded | Can’t load this question · moot didn’t answer. Check your connection and try again. · Try again |
| Revoke token | Revoke “{laptop}”? · Anything using it stops working at once. |
| Revoke invite | Revoke this invite? · Made by {Priya Nair}, {0 of 1 used}, ends {in 21 hours}. Nobody can join with it any more. |
| Delete webhook | Delete “{Deploys}”? · Its address stops working at once. (outgoing: Made by {Daan Visser}, {2 March, 09:20}. Events are no longer sent to {status.example.com}.) |
| Leaving with changes | Leave without saving? · What you changed here is lost. · Leave · Stay |
| Bots none | No bots yet · A bot is an account for a program. It posts with a token. (With bots, above them, and: For {Stroopwafel Software} only. In a card without a token: No tokens. In that of a webhook’s bot: Posts for a webhook, and has no tokens. See the webhooks) |
| New bot | New bot · It is in no channel at first. Add it where it should post. · Name · It stands above what the bot writes. · Handle · People use it to mention the bot. · Create · then as a new access token, which is called “First token”, and: {Stock bot} is in no channel yet. To add it, open the channel, press ⋯ and choose “Add people”. In #{general} that is “Add a bot”. · {Stock bot} is there, but it has no token. Make one with “New token”. (when only that failed) |
| New token for a bot | New token for {Stock bot} · then as a new access token |
| Edit a bot | Edit {Stock bot} · Name, Handle, their hints and the picture as above · Status: What it does, such as “Reports each build”. · Save changes · Saved. |
| Deactivate a bot | Deactivate {Stock bot}? · Its tokens stop working at once, and it can’t post any more. Its messages stay. You can reactivate it here, and then make a new token. |
| Deactivated bots | Deactivated · One that comes back needs a new token. (below it) · Reactivate |
| Webhooks none | No webhooks yet · Let another tool post into a channel, or send moot’s events to an address. |
| Invites none | No open invites · Create a link and send it to someone. |
| Invites failed | Can’t load the invites · Check your connection and try again. |
| Rows of Settings on a phone | Your name, picture and status · Your handle, passkeys and devices · What you hear about, and on which device · For the command line, a script or an agent · Who is in {Stroopwafel Software} · Links that let people in · Accounts for programs · Other tools post here, or get moot’s events · {Stroopwafel Software} |
| People in settings | Invite people · Message · Make owner · Make admin · Make member · With a new role, their Manage tokens can only write. (in the menu, below the roles) · Deactivate · Make {Priya Nair} a member? · They no longer run {Stroopwafel Software}. Bots whose token they made, and webhooks they made, stop until an admin makes new ones. · Make {Priya Nair} an owner? · An owner can do everything you can, also change your role or deactivate you. · Deactivated · Whoever comes back is a member. (below it) · Reactivate |
| Deactivate | Deactivate {Noor el Amrani}? · They can’t open {Stroopwafel Software} until you reactivate them. Other workspaces they are in stay open to them. Their messages stay. (below it) Open invite links stop working, so make new ones. Bots whose token they made, and webhooks they made, stop until an admin makes new ones. (below it) If they are a server admin, they can still get in with a sign-in link. A server admin can take that away first, in Server settings, People. (from "Open invite links" on it is the server that says it, as to a program) |
| Webhook delivery | Nothing has arrived yet · Last arrived {12 March, 14:29} · {1,240} in the last hour · {34} waiting · Last failed {12 March, 14:28}. The receiver took too long to answer. (or the reason for the failure, never what the receiver answered) |
| Webhook stopped | Stopped, because {Daan} is no longer an admin. Make a new one. |
| Push title | {Daan} in #{website} · {Daan} (in more than one workspace: {Daan} in #{website} · {Stroopwafel Software}) |
| Saved | Saved. |
| Link of a channel or a message | Copy link · Link copied. |
| Text and code of a message | Copy text · Copied. · Copy code (the button on a code block) |
| Message actions, for screen readers | More about your message · More about {Daan Visser}’s message · More about {Daan Visser} (in the list of people) · Edit message (the box) · Deleted message, {9:20 AM} |
| Any other failure | That didn’t work. Try again. (with the server’s message when it has one) |
| Number of a request | Number {7k2m9xqd} · Copied (behind it, after a press) · Copy this for the person who runs the server (tooltip) |

## 9. Identity

- **Name:** `moot`, always lower case, also at the start of a sentence. As a wordmark: Inter 600, −0.02em, `--text`.
- **Mark:** two round speech bubbles side by side, tails pointing apart: the two o's of moot, two people meeting. White on a blue tile. The right one is in front, with a gap in the tile's colour.

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
  <rect width="32" height="32" rx="7" fill="#2F6BE0"/>
  <path fill="#fff" d="M5.62 18.39A6.6 6.6 0 1 1 8.81 21.58L5 23.4z"/>
  <path fill="#fff" stroke="#2F6BE0" stroke-width="2.6" paint-order="stroke"
        d="M26.38 18.39A6.6 6.6 0 1 0 23.19 21.58L27 23.4z"/>
</svg>
```

| File | From it |
|---|---|
| `favicon.svg` | as above, both themes; `favicon-dot.svg` adds the red dot |
| `apple-touch-icon.png` 180, `icon-192.png`, `icon-512.png` | as above, square corners for Apple |
| `icon-maskable-512.png` | full tile, the bubbles at 80% |
| `badge-96.png` | the two bubbles in white on nothing, for Android notifications |

- The mark is the picture of every workspace too (24 px in the sidebar, 40 px on sign-in pages); the name tells them apart.
- **The app on a home screen is the server, not a workspace** (from M4): one app, with `id`, `start_url` and `scope` `/`, so
  switching stays inside it, and it opens the workspace one had last. Pushes are per workspace: the page registers the one
  `/sw.js` with the scope `/<workspace>/`, so the browser keeps a subscription for each, and a press on a notification opens a
  window of that workspace.
- The manifest has name `moot`, `display: standalone`, `background_color` and `theme_color` #F6F6F8.
- **moot.helico.app** uses the same `tokens.css`, Inter, mark, radii and both themes, at most 1080 px wide. The front page starts on the blue of the
  mark's tile, with one picture of the app, light or dark to match the visitor. Its pages are in [release.md](release.md#9-the-product-site). No tracking,
  no claims we cannot show. Its text follows section 8. The API reference uses the same layout, menu, footer and themes. In the app, Settings, Access tokens links to the reference.

## 10. Screen catalogue

The list the screenshot suite photographs, and the unit of design review: every row × {desktop 1440×900,
phone 390×844} × {light, dark}. A row is a screen in one state. Its id is `<screen>/<state>` and stable: file names, issues and
reviews use it. A new screen or state gets a row here first. "From" is the milestone that builds it.

The server is `moot serve --demo` signed in as Sanne, unless the row says otherwise. From M2.5 a path is one of `/stroopwafel`,
unless it is one of the server. People, channels and
messages are the demo team in [testing](testing.md), section 5; how a state is reached and held is its section 6. `kit` rows are photographed at full length, the one exception to
"the window only"; each shows what is built so far.

| Id | How to reach it | From |
|---|---|---|
| `setup/empty` | an empty server, its setup link | M1 |
| `setup/errors` | press "Make a passkey" with nothing filled in | M1 |
| `setup/no-token` | `/setup` on an empty native server | M1 |
| `setup/cloudflare` | `/setup` on an empty Cloudflare deployment | M5.9 |
| `setup/key` | then “Use a setup key”, before pasting anything | M5.9 |
| `setup/key-error` | then “Continue” without a key | M5.9 |
| `setup/key-retry` | the server refused the key; its field is empty and the account fields are still filled in | M5.9 |
| `setup/bad-token` | `/setup#wrong`, fill in, submit | M1 |
| `setup/passkey-failed` | fill in, submit, the authenticator refuses | M2.5 |
| `signin/empty` | signed out, `/login`, on a server that was set up; not the demo | M1 |
| `signin/not-set-up` | `/login` on a native server that nobody has set up | M5.3 |
| `signin/cloudflare` | `/login` on an empty Cloudflare deployment | M5.9 |
| `signin/named` | the same as `signin/empty` at `https://chat.example.com`, where the command has the address in it | M2.5 |
| `signin/limited` | press Sign in, `auth.start` answers 429 | M1 |
| `signin/failed` | press Sign in, the authenticator refuses | M2.5 |
| `signin/unknown` | sign in with a passkey that the server does not have | M2.5 |
| `signin/demo` | the demo, signed out, `/login` | M2.5 |
| `signin/demo-failed` | then press a person, `auth.demo` answers 500 | M2.5 |
| `signin/needs-https` | a server that was set up, at `http://moot.test:<port>/login` | M2.5 |
| `signin/other-address` | a server that was set up, with `MOOT_URL=https://chat.example.com`, at `http://moot.localhost:<port>/login`: a secure page for the browser, and not an address of moot | M2.5 |
| `signin/old-browser` | `/login` in a browser without `PublicKeyCredential` | M2.5 |
| `signin/provider` | `/login` on a server that was set up, with the login provider "Stroopwafel ID" | M5 |
| `signin/provider-unknown` | come back from it as somebody who has no account here | M5 |
| `link/rescue` | `/link` without a fragment, with a deployment receipt and the key field empty | M5.9 |
| `link/rescue-error` | try to sign in without a rescue key | M5.9 |
| `link/ready` | a sign-in link for Sanne | M2.5 |
| `link/passkey` | then "Sign in on this device" | M2.5 |
| `link/asking` | then "Make a passkey", and the browser goes on asking | M2.5 |
| `link/ended` | the same link again | M2.5 |
| `start/choose` | signed in as Sanne, `/`, nothing kept in this browser | M2.5 |
| `start/none` | signed in as somebody who was taken out of their only workspace, `/` | M2.5 |
| `start/none-admin` | `/` as Sanne, `account.show` answers without workspaces | M2.5 |
| `start/deleted` | `/` as Sanne, who had Canal Rowing Club open last, and it was deleted | M5 |
| `signin/signed-out` | on a server that was set up: signed in on a page, session ended elsewhere | M1 |
| `invite/empty` | signed out, a new invite link | M1 |
| `invite/handle-taken` | join as `daan` | M1 |
| `invite/provider` | the same link on a server with the login provider "Stroopwafel ID" | M5 |
| `invite/ended` | a cancelled invite link | M1 |
| `invite/signed-in` | a new invite link as Sanne, who is in already | M1 |
| `invite/join` | a new invite link of Stroopwafel Software, as Vera, who is only in Canal Rowing Club | M2.5 |
| `invite/taken-out` | the same as Noor, who was deactivated | M2.5 |
| `home/default` | `/` (wider than a phone this goes on to `#general`) | M0 |
| `home/loading` | `client.boot` held back | M1 |
| `home/failed` | `client.boot` answers 500 | M1 |
| `home/first-day` | `/` on an empty server just after setup | M1 |
| `home/workspace-menu` | press the workspace name; from M2.5 with two workspaces, one with something new | M0 |
| `home/server-warning` | the workspace menu when the server needs attention | M5.3 |
| `home/workspace-menu-member` | the same as Priya, who has one and is no server admin | M2.5 |
| `workspace-new/empty` | New workspace | M2.5 |
| `workspace-new/taken` | name `Stroopwafel`, Create workspace | M2.5 |
| `home/user-menu` | press your name (phone: your avatar) | M1 |
| `home/member` | as Priya | M1 |
| `conversation/long` | `#general`, at the newest message | M1 |
| `conversation/first-message` | `#general`, scrolled to the start | M1 |
| `conversation/odd-texts` | `#general`, scrolled to the address of 300 characters | M1 |
| `conversation/unread` | `#deploys`: 128 unread, opens at the "New" line | M2 |
| `conversation/scrolled-up` | `#general`, one page up, then Daan sends 3 | M1 |
| `conversation/code` | `#website` | M1 |
| `conversation/empty` | `#ideas` | M1 |
| `conversation/long-name` | `#customer-support-and-refund-requests-europe-2026` | M1 |
| `conversation/private` | `#money` | M2 |
| `conversation/not-joined` | `#design` | M1 |
| `conversation/archived` | `#hackathon-2025` | M1 |
| `conversation/archived-member` | the same as Priya | M1 |
| `conversation/loading` | `#general`, `message.list` held back | M1 |
| `conversation/failed` | `message.list` answers 500 | M1 |
| `conversation/failed-number` | the same, and the answer has a number | M5.3 |
| `conversation/failed-unsent` | the same, and a message that was not sent | M1 |
| `conversation/hover` | the mouse on a message of Daan (desktop only) | M1 |
| `conversation/hover-joined` | the mouse on a joined message: its time shows (desktop only) | M1 |
| `conversation/message-menu` | your own message: More (phone: press and hold) | M1 |
| `conversation/message-menu-other` | the same on Daan's, as Priya | M1 |
| `conversation/editing` | your own message, Edit | M1 |
| `conversation/delete` | your own message, Delete | M1 |
| `conversation/sending` | send with `message.send` held back | M1 |
| `conversation/not-sent` | send with `message.send` answering 500 | M1 |
| `conversation/not-sent-number` | the same, and the answer has a number | M5.3 |
| `conversation/channel-menu` | ⋯ in the header | M1 |
| `conversation/reconnecting` | server stopped, 4 s | M1 |
| `conversation/unreachable` | server stopped, 31 s | M1 |
| `conversation/updated` | `client.boot` answers version 0.0.1, so the first `ping` differs | M1 |
| `conversation/crash` | `message.list` answers something that is no list | M1 |
| `conversation/people` | `#general`, people button (phone: the name) | M1 |
| `conversation/people-bot` | `#general`, people button, while a bot is not in it | M5 |
| `conversation/people-menu` | `#website`, people button, ⋯ on a person | M2 |
| `conversation/people-remove-bot` | `#deploys`, people button, ⋯ on the bot of the webhook, Remove from channel | M5 |
| `conversation/notify-menu` | the bell in the header | M2 |
| `conversation/back-count` | `#website`, while Daan's direct message is unread (phone only) | M2 |
| `conversation/mentioned` | `#website`, at the mention of Sanne | M2 |
| `conversation/reactions` | `#general`, at the message with 12 | M2 |
| `conversation/thread-open` | `#general`, the thread of 14 | M2 |
| `conversation/thread-one` | the thread of one | M2 |
| `conversation/thread-empty` | "Reply in thread" on a message without replies | M2 |
| `conversation/thread-scrolled-up` | the thread of 14 at its first message | M2 |
| `conversation/thread-deleted` | the thread whose root was deleted | M2 |
| `conversation/thread-loading` | the thread, its `message.list` held back | M2 |
| `conversation/thread-failed` | the thread, its `message.list` answers 500 | M2 |
| `conversation/thread-not-joined` | `#design`, a thread that Priya has answered in | M2 |
| `conversation/thread-news` | Daan replies in a thread of Sanne while she is in `#website`; open `#general` | M2 |
| `conversation/typing` | `#general`, Priya types | M4 |
| `conversation/pictures` | `#platform` | M3 |
| `conversation/viewer` | `#platform`, press the message of four pictures | M3 |
| `conversation/viewer-one` | `#platform`, press "How 2.4 fits together", the only picture of its message | M3 |
| `conversation/viewer-delete` | the bin in `conversation/viewer` | M3 |
| `conversation/files-failed` | `#platform`, the pictures answer 404 | M3 |
| `direct/one` | Daan | M2 |
| `direct/several` | Priya and Bram | M2 |
| `direct/long-name` | Jeroen | M2 |
| `direct/right-to-left` | a new one with Omar | M2 |
| `direct/bot` | a new one with the bot "Deploys" | M5 |
| `direct/notes` | Sanne's notes to herself, nothing in them yet | M5 |
| `direct/deactivated` | Noor | M2 |
| `direct/files` | Daan, at the PDF, ZIP and sound | M3 |
| `composer/text` | four lines in `#general` | M1 |
| `composer/too-long` | one character over the limit | M1 |
| `composer/at` | `@d` | M2 |
| `composer/at-channel` | `@ch` | M2 |
| `composer/hash` | `#d` | M2 |
| `composer/emoji` | `:ta` | M2 |
| `composer/files` | one file in, one held at 40%, one failed | M3 |
| `composer/drop` | a file dragged over the conversation | M3 |
| `emoji/open` | React on a message | M2 |
| `emoji/found` | then `heart` | M2 |
| `emoji/none` | then `zzzz` | M2 |
| `profile/other` | press Priya | M2 |
| `profile/me` | press Sanne | M2 |
| `profile/long-name` | press Jeroen | M2 |
| `profile/bot` | press Deploys | M2 |
| `profile/deactivated` | press Noor | M2 |
| `channel-new/empty` | + beside Channels | M1 |
| `channel-new/coming` | the same, with the file of the dialogs held back | M2.5 |
| `channel-new/private` | switch Private on | M2 |
| `channel-new/taken` | name `website`, submit | M1 |
| `channel-edit/default` | `#general`, ⋯, Edit channel | M1 |
| `channel-add-people/picked` | `#money`, which is private, ⋯, Add people, pick two | M2 |
| `channel-add-people/bot` | `#general`, ⋯, Add a bot | M5 |
| `channel-add-people/everyone` | the same in `#random` | M2 |
| `channel-leave/confirm` | `#money`, ⋯, Leave channel | M2 |
| `channel-leave/undo` | `#random`, the same: the toast | M1 |
| `channel-archive/confirm` | `#website`, ⋯, Archive channel | M1 |
| `message-new/empty` | + beside Direct messages | M2 |
| `message-new/picked` | pick two | M2 |
| `invite-people/empty` | Invite people | M1 |
| `invite-people/coming` | the same, with the file of the dialogs held back | M2.5 |
| `invite-people/created` | then Create link, on a server with an https `MOOT_URL` | M1 |
| `invite-people/local` | the same, the link's host is this computer | M1 |
| `channels/default` | `/channels` | M1 |
| `channels/archived` | with "Show archived" | M1 |
| `channels/none` | `zzz` in the field | M1 |
| `channels/loading` | `channel.list` held back | M1 |
| `channels/coming` | the list itself held back: it is in the file of the dialogs | M2.5 |
| `search/empty` | `/search` | M3 |
| `search/results` | `export` | M3 |
| `search/filtered` | then From: Daan, last 30 days | M3 |
| `search/filter-open` | the From list | M3 |
| `search/dates` | then When: Between two days | M5 |
| `search/none` | `zzz` with a filter | M3 |
| `search/loading` | `message.search` held back | M3 |
| `search/failed` | `message.search` answers 500 | M3 |
| `palette/empty` | Mod+K (phone: the search box) | M1 |
| `palette/typed` | `ma` | M1 |
| `palette/none` | `zzz` | M1 |
| `palette/opening` | a person without a conversation, `dm.open` on its way | M2 |
| `palette/failed` | the same, refused: the toast above it | M2 |
| `palette/failed-number` | the same, and the answer has a number | M5.3 |
| `shortcuts/default` | Mod+/ | M1 |
| `settings/account` | `/settings/account`, with two passkeys, one of another host name, and three sessions besides this one | M2.5 |
| `settings/account-taken` | handle `daan`, Save | M2.5 |
| `settings/account-end` | the same on a phone, scrolled to the end; only on a phone | M5 |
| `settings/account-link` | signed in by a link, no passkey yet | M2.5 |
| `settings/add-device` | Add a device | M2.5 |
| `settings/passkey-rename` | Rename on one | M2.5 |
| `settings/passkey-remove` | Remove on one | M2.5 |
| `settings/passkey-again` | Add a device, `account.sign_in_link` answers that a passkey is needed first | M2.5 |
| `settings/provider` | `/settings/account` on a server with the login provider "Stroopwafel ID", with a passkey, not connected | M5 |
| `settings/provider-connected` | the same, connected | M5 |
| `settings/provider-only` | connected, and no passkey: no Disconnect, and why | M5 |
| `settings/provider-disconnect` | connected, Disconnect | M5 |
| `settings/provider-again` | connected, no passkey, Add a device, `account.sign_in_link` answers that the provider is needed first | M5 |
| `account/allow` | the link that `webhook.create` answers to a token of Sanne that may manage: “Deploys”, into `#deploys` | M5 |
| `account/allow-workspace` | the link that `workspace.delete` answers to a token of the server: Canal Rowing Club | M5 |
| `account/allow-agent` | the same as `account/allow`, but `token.create`, asked over MCP | M5 |
| `account/allow-browser` | the link of `push.subscribe` | M5 |
| `account/allow-browser-yes` | then Allow: the button that does it | M5 |
| `account/allow-changed` | Allow in `account/allow`, and `#deploys` got another name meanwhile | M5 |
| `account/allow-passkey-first` | the same as `account/allow`, `allow.show` says that there is no passkey yet | M5 |
| `account/allow-done` | Allow in `account/allow` | M5 |
| `account/allow-refused` | the same, and `#deploys` was archived meanwhile | M5 |
| `account/allow-no` | No in `account/allow` | M5 |
| `account/allow-over` | `/account/allow#wrong` | M5 |
| `account/tokens` | `/account/tokens`, one of each kind | M5 |
| `account/tokens-empty` | the same as Priya, who is no server admin | M5 |
| `account/token-new` | New token | M5 |
| `account/token-created` | New token, a name, Create | M5 |
| `account/token-revoke` | Revoke on one | M5 |
| `server/workspaces` | `/server/workspaces`, with a third one that Sanne is not in | M2.5 |
| `server/workspace-menu` | ⋯ on Canal Rowing Club | M5 |
| `server/workspace-delete` | then Delete | M5 |
| `server/workspaces-deleted` | `/server/workspaces`, Canal Rowing Club was deleted | M5 |
| `server/actions` | `/server/actions`, a long list | M5.3 |
| `server/actions-empty` | nothing in the last year | M5.3 |
| `server/health` | `/server/health`, all is well now, two slow requests earlier | M5.3 |
| `server/health-wrong` | the disk is nearly full | M5.3 |
| `server/health-empty` | no workspaces and no problems | M5.3 |
| `server/health-log` | the end of the page, while logging more | M5.3 |
| `server/people` | `/server/people` | M2.5 |
| `server/people-menu` | ⋯ on Daan | M2.5 |
| `server/sign-in-link` | then Make a sign-in link, and yes | M2.5 |
| `settings/list` | `/settings`: the list on a phone, Profile when wider | M0 |
| `settings/profile` | `/settings/profile` | M4 |
| `settings/profile-saved` | change the name, Save | M4 |
| `settings/profile-leave` | change the name, then the way out | M4 |
| `settings/profile-refused` | as Aiko, who has no picture: a file that is none | M4 |
| `settings/notifications` | permission not asked yet | M4 |
| `settings/notifications-on` | switched on | M4 |
| `settings/notifications-blocked` | permission denied | M4 |
| `settings/notifications-iphone` | on an iPhone, not on the Home Screen yet; only on a phone | M4 |
| `settings/people` | `/settings/people` | M5 |
| `settings/people-member` | the same as Priya | M5 |
| `settings/people-menu` | ⋯ on Daan | M5 |
| `settings/people-make-member` | then Make member | M5 |
| `settings/people-make-owner` | then Make owner | M5 |
| `settings/people-deactivate` | ⋯ on Daan, Deactivate | M5 |
| `settings/people-deactivated` | and yes: scrolled to who is out | M5 |
| `settings/invites` | `/settings/invites` | M1 |
| `settings/invites-member` | the same as Priya: only her own | M1 |
| `settings/invites-empty` | the same on a server just set up | M1 |
| `settings/workspace` | `/settings/workspace` | M1 |
| `settings/tokens` | `/settings/tokens`, one of each kind | M5 |
| `settings/tokens-busy` | the same, one of them had 1,240 calls in the last hour | M5.3 |
| `settings/tokens-empty` | the same as Priya | M5 |
| `settings/token-new` | New token | M5 |
| `settings/token-new-manage` | then Manage | M5 |
| `settings/token-created` | New token, a name, Create | M5 |
| `settings/token-revoke` | Revoke on one | M5 |
| `settings/bots` | `/settings/bots`, a bot with two tokens beside that of a webhook | M5 |
| `settings/bot-menu` | ⋯ on the first | M5 |
| `settings/bot-edit` | then Edit | M5 |
| `settings/bot-deactivate` | ⋯, Deactivate | M5 |
| `settings/bots-deactivated` | and yes: scrolled to who is out | M5 |
| `settings/bots-empty` | on a server just set up | M5 |
| `settings/bot-new` | New bot | M5 |
| `settings/bot-created` | then a name, Create | M5 |
| `settings/actions` | `/settings/actions`, a long list | M5.3 |
| `settings/actions-empty` | no actions yet | M5.3 |
| `settings/account-links` | sign-in links made by other people in the last year, with who and when | M5.3 |
| `settings/webhooks` | `/settings/webhooks`: one that works, one that fails, one not yet used and a very busy one | M5 |
| `settings/webhooks-stopped` | the same, made by somebody who is no admin any more | M5 |
| `settings/webhooks-empty` | on a server just set up | M5 |
| `settings/webhook-incoming` | New incoming webhook | M5 |
| `settings/webhook-outgoing` | New outgoing webhook | M5 |
| `settings/webhook-created` | make the incoming one | M5 |
| `settings/webhook-secret` | make the outgoing one | M5 |
| `not-found/page` | `/nothing/here` | M0 |
| `not-found/conversation` | `/c/99999` | M1 |
| `not-found/workspace` | `/nothing-here/`, signed in | M2.5 |
| `no-ui/page` | the binary built without `ui/dist` | M0 |
| `kit/foundations` | `/kit/foundations`: every colour with its name and pair, type, spacing, radii, shadows, all icons, the mark at 16, 24, 40, 180 px | M0 |
| `kit/controls` | `/kit/controls`: buttons, fields, selects, switches in every variant, size and state | M0 |
| `kit/lists` | `/kit/lists`: sidebar rows, list rows, avatars, tags, pills, skeletons, empty states | M0 |
| `kit/overlays` | `/kit/overlays`: menu, popover, command list, tooltip, toast, page bar, notice, drawn open in place | M0 |
| `kit/dialog` | `/kit/dialogs`, press "New channel", then "Create channel": a form with an error | M0 |
| `kit/confirm` | `/kit/dialogs`, press "Delete message" | M0 |
| `kit/messages` | `/kit/messages`: every kind of message, reaction, file and composer | M1 |

## 11. The quality bar

For the designer agent. Look at every screenshot at full size; items marked ▶ need the running app. How a
review runs, who does it, the answer's format and when a milestone passes are in [testing](testing.md),
section 8. A finding names its rule as `ui.md, item 7`. Judge against this page, not against taste. When this page is wrong,
that is a finding too.

The columns say how bad a failure is. Blocker: a person cannot do or read something, or it looks broken. Major: someone notices
in the first minute. Minor: only a careful eye sees it. An empty cell means: use the nearest one. "Scan" means the UX scan
measures it on every screen: look, but do not measure again. For items 3, 4 and 13 crop and enlarge.

| # | Check | Blocker | Major | Minor |
|---|---|---|---|---|
| **Structure** | | | | |
| 1 | Nothing is cut off, overlaps, or leaves the window; the page itself never scrolls. Scan | text or a control lost | visible overlap | 1–2 px |
| 2 | Left edges line up: header, messages, dividers and composer on `--gutter`; names, text, chips and thread lines on one column. Scan | | off by 4 px or more | off by 1–3 px |
| 3 | Gaps are those of Anatomy (section 4), else on the 4 px grid, and equal gaps are equal (rows, fields, buttons) | | a gap that changes the grouping | one off value |
| 4 | Icons sit on the text's middle; pills and dots are centred | | clearly off | 1 px |
| 5 | Widths and heights match sections 2 to 4 (header 52, rows 28, controls 32, dialogs 480). Scan | | a different size | up to 2 px |
| **Hierarchy** | | | | |
| 6 | Blur your eyes: messages first, then the selected channel, then everything else | | chrome is louder than messages | |
| 7 | At most one primary button per view; destructive actions are last and never primary outside a confirmation | delete as the easy press | two primaries | |
| 8 | Unread, mentioned, selected, quiet and read rows can be told apart at a glance, and without colour | cannot tell unread | weak difference | |
| 9 | A new person can name what the screen is for and what to press in 5 seconds | no | has to look for it | |
| **Type** | | | | |
| 10 | Only sizes and weights from section 2; Inter really loaded. Scan | | fallback font, other size | wrong weight |
| 11 | Long names end in "…" and the rest of the row stays; long words and addresses wrap | pushes controls away | cut without "…" | |
| 12 | Text lines at most 680 px, code and tables 800; no single word alone in a title or button | | no limit | lone word |
| 13 | Numbers and times line up and do not jitter | | | misaligned |
| **Colour** | | | | |
| 14 | Text 4.5:1 on its real background (scan). Focus ring, check box, radio, switch, presence dot, and an icon that is a control's only content 3:1 on `--bg` and `--sidebar`. The border of a field, select or secondary button is a hairline on purpose | text under 3:1 | text under 4.5:1, or one of these under 3:1 | |
| 15 | Only token colours (scan); blue means "for you" or "press", red only errors and delete | | a foreign colour | |
| 16 | Dark theme: no white flash, no light boxes, borders visible, shadows still separate layers | unreadable part | a light leftover | faint border |
| 17 | Light and dark show the same things in the same places | something missing | layout differs | |
| **Consistency** | | | | |
| 18 | The same thing looks the same everywhere (rows, dialogs, menus, empty states, avatars); compare with the `kit` rows | | a one-off style | small drift |
| 19 | Icons: one stroke, one size, one meaning each | an empty icon | another family | |
| 20 | People are round, bots are rounded squares with a "Bot" tag; presence dots only on people | | wrong shape | |
| **States** | | | | |
| 21 | Every catalogue state exists and matches section 5 | state missing | differs in content | |
| 22 | Empty states: icon, one title, one sentence, at most one button, in the middle of their area | blank area | no way forward | |
| 23 | Errors say what happened and what to do, next to the place, and keep what was typed | input lost, dead end | far from its cause | |
| 24 | ▶ Loading: skeleton only after 150 ms, shaped like what comes, no jump when it comes | endless | jump over 4 px | flash |
| 25 | Density: a 900 px window shows at least 12 one-line messages from different people | | under 10 | |
| **Phone** | | | | |
| 26 | One pane, a clear way back, nothing under the notch or the home bar | no way back | under a safe area | |
| 27 | Targets 44 px (scan); nothing needs hover | an action without touch | under 44 px | |
| 28 | ▶ With the keyboard open the composer sits on it and the newest message is visible | composer hidden | jumps | |
| 29 | Dialogs, menus and pickers are sheets with full-width buttons | | a desktop dialog | |
| **Behaviour** ▶ | | | | |
| 30 | Send, reply, react, edit, delete, upload, search and jump work and answer within 100 ms | any fails | slower than 300 ms with nothing shown | |
| 31 | Scroll: stays at the bottom when there, does not move when not, keeps its place when older messages, pictures or a pane arrive | loses your place | moves over 4 px | |
| 32 | The unread line, pills and tab title agree, and clear when read, in two tabs at once | count stays or lies | late by over 2 s | |
| 33 | Motion: only what section 2 lists, 220 ms at most; none with reduced motion | | something else moves | wrong time |
| 34 | Network cut and back: bar, "Not sent" and "Try again", nothing lost, nothing twice | lost or doubled | no sign of it | |
| **Focus** ▶ | | | | |
| 35 | All of section 7 works; Tab reaches everything in reading order; focus returns after closing | trapped or lost | wrong order | |
| 36 | The focus ring shows on every control, whole, in both themes, and not after a mouse press. The composer shows its focus by its border alone | none | cut off | |
| 37 | Screen reader names: no control without one, no two alike in one place; new messages are said once | unnamed control | unclear name | |
| **Words** | | | | |
| 38 | Texts are those of section 8, or quoted in section 5; sentence case; no jargon, codes or "null" | raw error or code shown | other words | punctuation |
| 39 | Counts and plurals are right (1 reply, 2 replies; 1 person) | | wrong | |
| 40 | Nothing looks taken from another product: colours, icons, wording, exact visuals | a copied mark or name | clear imitation | |

## 12. What the UI needs from the contract

Each line is needed by a behaviour above. If the contract page differs, one of the two must change.

| Need | For |
|---|---|
| `client.boot`, per channel: read mark, `unread_count` (top-level messages), `mention_count` (messages for me, replies too), newest message time, my notify level | sidebar, unread line, tab title |
| `setup.finish` and `workspace.create` make `#general`; everyone who joins is in it | the first screen is never empty |
| `channel.list`: number of people, topic, whether I am in it. Tokens and sessions: when last used | channel browser, settings |
| `client.boot`, per channel: ids of the threads with replies for me after my read mark | "New replies in a thread" |
| On a root message: reply count, last reply time, up to 3 people who replied | thread line |
| `message.send` takes a `nonce` chosen by the client; the answer and the event carry it; the same message with the same nonce again answers with the first one, and another message with it is refused | no double messages, and none that is lost |
| Reactions on a message: emoji, user ids, in the order first used | chips and names |
| A deleted root with replies stays in `message.list` with `deleted_at` set and no text | placeholder |
| Presence is `active` or `away` (also with no page open); bots and deactivated people have none | dots |
| Errors: a stable code, the field when it is one field, seconds to wait when limited, the limit when too big | field errors, waits |
| A picture used as an avatar is not swept after a day, and every signed-in person may read it | avatars |
| An admin may change a bot's name, handle, status and picture, and make, list and revoke its tokens | Bots |
| `invite.create`, `token.create`, `webhook.create` answer with the secret once; lists never do | "shown once" |
| Limits: message length and upload size in `client.boot` | counter, hints |
| `account.show`: my workspaces with address, name, whether something is unread, and how much is for me | switcher, the dot, `/` |
| `account.show` and `workspace.list`: the deleted ones, by whom, and until when they can come back | `/`, Server settings |
| `server.info`: `open_url`, when passkeys do not work at the address of the page | the signed-out pages |
| `prove` in an error: `passkey` when a passkey is needed first, `provider` when it is the login provider | "Use your passkey again" and "Sign in with {Stroopwafel ID} again", in one place |
| `server.info`: `provider`, its name; `account.show`: `connected` | the signed-out pages, Account |
| `Passkey.works_here` and `Passkey.current`; `invite.show`: whether I am in, out or neither; for a server admin the workspaces of each person | Account, the invite page, Server settings |
| The version, in `client.boot` and in each `ping` | "moot was updated" |

## 13. Not in v1

A picture for a workspace · going to a workspace with a key · another address for a workspace · leaving a workspace · a push for all workspaces with one
switch · signing in through autofill ·
Sound and a setting for it · `@here` · mark as unread · "also send to the channel" · emoji skin tones · syntax colours ·
collapsing long messages · hiding the sidebar · panes one can resize · a pop-up for a new message · swipe gestures · a QR code for invites · "joined" and "left" lines in a conversation ·
setting yourself away · a sheet of all files in a channel · a formatting toolbar · an app badge count.
