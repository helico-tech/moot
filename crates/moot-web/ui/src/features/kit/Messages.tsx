import { type ReactNode, useRef, useState } from "react";
import type { Message as Of } from "@/api/messages";
import type { Unsent } from "@/api/unsent";
import type { Upload } from "@/api/uploads";
import type { Face } from "@/components/ui/avatar";
import { ComposerBox } from "@/features/conversation/Composer";
import { ConversationSkeleton } from "@/features/conversation/ConversationSkeleton";
import { DayLine } from "@/features/conversation/DayLine";
import { EditorBox } from "@/features/conversation/Editor";
import { Message } from "@/features/conversation/Message";
import type { Filing } from "@/features/conversation/Files";
import { NotSent } from "@/features/conversation/Messages";
import type { Reacting } from "@/features/conversation/Reactions";
import { ThreadLine } from "@/features/thread/ThreadLine";
import { ThreadSkeleton } from "@/features/thread/ThreadSkeleton";
import type { File as Sent } from "@/lib/files";
import { type Names, NamesContext } from "@/lib/mentions";
import { bot, bram, fleur, jeroen, omar, pictured, priya, daan } from "./people";

const NINE = Date.UTC(2026, 2, 12, 9, 20), MINUTE = 60_000;

const TEXT = `**Bold**, *italic*, ~~gone~~ and \`code\` in a line. A [link with a name](https://example.com/export) and one without: https://example.com/export

> What somebody else said,
> on two lines.

- The invoices
- The customers
  - and the short ones

1. Choose a year
2. Export

- [x] Tests
- [ ] Release notes

# A title is a bold line

---

| Plan | Export |
|---|---|
| Team | yes |
| Free | no |`;
const CODE = "```js\nfor (const version of await versions({ app: \"invoices\" })) page.append(row(version, `${version.changes} changes, live since ${version.date}, by ${version.author}`));\n// Green means live.\n```";
const LONG = "Our route to the trade fair: https://maps.example.com/route?from=stroopwafel&to=trade-fair-hall-4&by=train&leave=2026-05-08T06:12&change=utrecht+arnhem+cologne&seats=3&class=2&table=yes&quiet=yes&back=2026-05-09T17:45&hotel=near-hall-4";

let ids = 0;
const of = (text: string, minutes = 0, more: Partial<Unsent> = {}): Unsent => ({
  id: ++ids, channel_id: 1, user_id: 1, text, nonce: `${ids}`, created_at: NINE + minutes * MINUTE, edited_at: null, deleted_at: null,
  thread_id: null, reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], named_user_ids: [], for_user_ids: [], files: [], ...more,
});

const PEOPLE = new Map([pictured, daan, priya, bram, fleur, omar, jeroen, bot].map((user) => [user.id, user]));
const REACTING: Reacting = { me: pictured.id, people: PEOPLE, onReact: () => {} };
const by = (emoji: string, ...user_ids: number[]) => ({ emoji, user_ids }), all = [...PEOPLE.keys()];
const REACTIONS: Row[] = [
  { message: of("The first customer uses 2.4.", 0, { reactions: [by("🎉", daan.id)] }), author: daan },
  { message: of("One of them is yours, and one is long.", 0, { reactions: [by("🎉", ...all), by("👀", priya.id, bram.id), by("все-за-это", daan.id)] }), author: priya },
  { message: of("@sanne as many as there can be.", 0, { named_user_ids: [1], reactions: [..."👍😂🎉👀✅🙏💐🧇🍀💪🦆👏👋😢🔥🌧🥐🍲🚀☕"].map((emoji, i) => by(emoji, ...all.slice(i % 4, (i % 4) + 1 + (i % 3)))) }), author: bram, forYou: true },
];

/** Drawn here, for the kit has no server. A `url` of nothing does not load, and no film or sound does. */
const hills = (w: number, h: number) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 100 100" preserveAspectRatio="none"><path fill="#A9C7D6" d="M0 0h100v100H0z"/><path fill="#7FA182" d="M0 60q30-25 55-5t45-10v55H0z"/><path fill="#4F7C62" d="M0 85q40-25 100-5v20H0z"/></svg>`)}`;
const file = (name: string, type: string, size: number, width: number | null = null, height: number | null = null, url = width && height ? hills(width, height) : ""): Sent => ({ id: ++ids, user_id: 1, message_id: 1, name, type, size, width, height, url, created_at: NINE });
const image = (name: string, width: number, height: number, url?: string) => file(name, "image/png", 48_000, width, height, url);
const NONE = "data:image/png;base64,AAAA";
/** Something that is there, and no film and no sound: a page takes those only from its own address. */
const SILENT = "/favicon.svg";
const FILING: Filing = { me: pictured.id, admin: false, onOpen: () => {}, onDelete: () => {}, onPlays: () => {} };
const FILES: Row[] = [
  { message: of("One picture has its own shape.", 0, { files: [image("dashboard.png", 1600, 900)] }), author: daan },
  { message: of("", 1, { files: [image("tower.png", 600, 1800)] }), author: daan, joined: true },
  { message: of("A small one, a very wide one, and one of which nobody knows how large it is.", 0, { files: [image("icon.png", 24, 24)] }), author: priya },
  { message: of("", 1, { files: [image("panorama.png", 4000, 300)] }), author: priya, joined: true },
  { message: of("", 2, { files: [file("scan.png", "image/png", 48_000, null, null, hills(300, 500))] }), author: priya, joined: true },
  { message: of("Several are squares. One of these is gone.", 0, { reactions: [by("👍", daan.id)], files: [image("one.png", 1600, 900), image("two.png", 900, 1600), image("three-with-a-name-that-is-long.png", 800, 800, NONE), image("four.png", 800, 600), image("five.png", 1200, 1200)] }), author: bram },
  { message: of("One that is gone, and a film and a sound that are too.", 0, { files: [image("dashboard-in-the-dark-theme.png", 1600, 900, NONE), file("demo.mp4", "video/mp4", 18_400_000, null, null, SILENT), file("paid.mp3", "audio/mpeg", 240_000, null, null, SILENT)] }), author: jeroen },
  { message: of("All else is a card.", 0, { files: [file("export-plan.pdf", "application/pdf", 1_240_000), file("the-dashboard-as-it-was-in-spring-before-we-changed-it.svg", "image/svg+xml", 3_800), file("old-film.avi", "video/x-msvideo", 94_000_000), file("invoices.zip", "application/zip", 12)] }), author: pictured },
];

type Row = { message: Of; author: Face; joined?: boolean; lit?: boolean; forYou?: boolean; live?: boolean; sending?: boolean; editor?: ReactNode; children?: ReactNode };
const Shown = ({ joined = false, lit = false, live = true, ...row }: Row) => <Message joined={joined} lit={lit} live={live} stop reacting={REACTING} filing={FILING} writes {...row} />;

const failed = of("Is anybody at the office?", 0, { failed: true });
const PLAIN: Row[] = [
  { message: of("The new dashboard is on staging."), author: daan },
  { message: of("Have a look when you can.", 1), author: daan, joined: true },
  { message: of("It shows the late invoices first.", 3, { edited_at: NINE + 5 * MINUTE }), author: daan, joined: true },
  { message: of("Deploy 196 is live: the phone hours are at the top of the contact page"), author: bot },
  { message: of("A picture in place of the letters."), author: pictured },
  { message: of("A name that is long."), author: jeroen },
  { message: of("سأنقل النسخ الاحتياطية إلى الخادم الجديد غدًا في الساعة التاسعة صباحًا."), author: omar },
  { message: of("🎉 :waffle:"), author: fleur },
  { message: of("Somebody was sent to this one."), author: bram, lit: true },
];
const MARKS: Row[] = [
  { message: of(TEXT), author: bram },
  { message: of(CODE), author: bram },
  { message: of(LONG), author: jeroen },
  { message: of("<img src=x onerror=alert(1)> is shown as text, as it should be."), author: bram },
];

/** Of the team, and of `#general`. */
const NAMES: Names = {
  me: 1,
  people: new Map([["sanne", pictured], ["daan", daan], ["deploys-bot", bot]].map(([handle, user]) => [handle as string, { ...(user as Face), deactivated_at: null }])),
  channels: new Map([["general", 1]]),
  everyone: true,
};
const FOR_YOU: Row[] = [
  { message: of("@sanne can you check the numbers? @daan has the list, and @nobody is only text."), author: daan },
  { message: of("`@sanne` in code is nobody. This one follows, and is for everybody in #general: @channel", 1), author: daan, joined: true },
  { message: of("And this one is for @daan and @deploys-bot alone."), author: bram },
].map((row, i) => ({ ...row, message: { ...row.message, mentions: i < 2 ? [1, 2] : [2, 12] }, forYou: i < 2 }));

const THREADS: [Of, Face[], boolean][] = [
  [of("One answer.", 0, { reply_count: 1, last_reply_at: NINE + 5 * MINUTE }), [daan], false],
  [of("Many, and some are new to you.", 0, { reply_count: 128, last_reply_at: NINE + 50 * MINUTE }), [omar, fleur, bot], true],
  [of("The last one was on another day.", 0, { reply_count: 4, last_reply_at: NINE - 10 * 24 * 60 * MINUTE }), [bram, pictured], false],
  [of("", 0, { deleted_at: NINE + MINUTE, reply_count: 2, last_reply_at: NINE + 5 * MINUTE }), [jeroen, daan], false],
];

/** Files on their way, there, and not. */
const UPLOADS = ([
  ["export-plan.pdf", 1_240_000, "application/pdf", { part: 0.4 }],
  ["the-dashboard-as-it-was-in-spring-before-we-changed-it.jpeg", 3_800_000, "image/jpeg", { part: 1 }],
  ["demo.mp4", 48_000_000, "video/mp4", { part: 0, failed: true }],
] as const).map(([name, size, type, state], i): Upload => ({ key: i, source: { name, size, type } as File, ...state, ...(state.part === 1 && { file: { id: i, user_id: 1, message_id: null, name, size, type, width: null, height: null, url: "", created_at: NINE } }) }));

/** One that one can type in. It has no server. */
function Write({ name, text: first, limit = 8000, uploads = [], busy = false }: { name: string; text: string; limit?: number; uploads?: Upload[]; busy?: boolean }) {
  const box = useRef<HTMLTextAreaElement>(null), [text, setText] = useState(first), none = () => {};
  return <ComposerBox box={box} boot={{ max_message: limit }} to={`#${name}`} text={text} onText={setText} onSubmit={() => setText("")} uploads={uploads} busy={busy} onAdd={none} onAgain={none} onRemove={none} />;
}
function Edit({ text: first }: { text: string }) {
  const box = useRef<HTMLTextAreaElement>(null), [text, setText] = useState(first), back = () => setText(first);
  return <EditorBox box={box} boot={{ max_message: 8000 }} text={text} onText={setText} onSubmit={back} onCancel={back} />;
}

/** As wide as a conversation: its edges are those of the messages. */
const Part = ({ title, children }: { title: string; children: ReactNode }) => (
  <section className="mt-12">
    <h2 className="mb-4 px-(--gutter) text-title">{title}</h2>
    {children}
  </section>
);

/** `/kit/messages`: what a conversation is made of. */
export default function Messages() {
  return (
    <main className="mx-auto max-w-260 py-8 mt-[env(safe-area-inset-top)] mb-(--safe-bottom)">
      <h1 className="px-(--gutter) text-hero">Messages</h1>
      <p className="mt-1 px-(--gutter) text-muted-foreground">What a conversation is made of, in every state.</p>

      <Part title="Message">
        <DayLine day="Yesterday" />
        {PLAIN.map((row) => <Shown key={row.message.id} {...row} />)}
        <DayLine unread />
        <Shown message={of("Nobody has read this one yet.")} author={daan} />
        <DayLine day="Today" unread />
        <Shown message={of("Nor this one, and it is also the first of its day.")} author={priya} />
      </Part>
      <Part title="Names">
        <NamesContext value={NAMES}>{FOR_YOU.map((row) => <Shown key={row.message.id} {...row} />)}</NamesContext>
      </Part>
      <Part title="Reactions">
        <NamesContext value={NAMES}>{REACTIONS.map((row) => <Shown key={row.message.id} {...row} />)}</NamesContext>
      </Part>
      <Part title="Files">{FILES.map((row) => <Shown key={row.message.id} {...row} />)}</Part>
      <Part title="Threads">
        {THREADS.map(([root, users, news]) => (
          <Shown key={root.id} message={root} author={priya}><ThreadLine root={root} users={users} today={NINE + 60 * MINUTE} news={news} onOpen={() => {}} /></Shown>
        ))}
      </Part>
      <Part title="Text">{MARKS.map((row) => <Shown key={row.message.id} {...row} />)}</Part>
      <Part title="Your own">
        <Shown message={of("On its way for a while.")} author={pictured} live={false} sending />
        <Shown message={failed} author={pictured} live={false}><NotSent message={failed} again={undefined} /></Shown>
        <Shown message={of("The export is live.")} author={pictured} editor={<Edit text="The export is live." />} />
      </Part>
      <Part title="Composer">
        <div className="flex flex-col gap-4">
          <Write name="general" text="" />
          <Write name="website" text={"The training starts at eight.\nWho comes along?"} />
          <Write name="ideas" text="Nearly as long as it can be." limit={60} />
          <Write name="random" text="This is longer than it can be." limit={18} />
          <Write name="platform" text="The plan, and how it looks." uploads={UPLOADS} />
          <Write name="design" text="Goes when they are in." uploads={UPLOADS.slice(0, 1)} busy />
        </div>
      </Part>
      <Part title="Loading"><ConversationSkeleton /></Part>
      <Part title="Loading a thread"><div className="max-w-100"><ThreadSkeleton /></div></Part>
    </main>
  );
}
