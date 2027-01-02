import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { type Choice, Combobox } from "@/components/ui/combobox";
import { type Command, CommandInput, CommandList } from "@/components/ui/command-list";
import { CompletionList } from "@/components/ui/completions";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Menu, MenuGroup, MenuItem, MenuLine, MenuLink, MenuNote } from "@/components/ui/menu";
import { PageBar } from "@/components/ui/page-bar";
import { Sheet } from "@/components/ui/sheet";
import { RequestNumber } from "@/components/ui/request-number";
import { newToaster, ToastProvider, Toasts } from "@/components/ui/toast";
import { Tooltip, TooltipProvider } from "@/components/ui/tooltip";
import { OnlyHere } from "@/features/invites/InvitePeople";
import { MessageMenu, NotifyMenu, Reactions } from "./Dialogs";
import { Row, Section, Shown, Stage } from "./parts";
import { bot, jeroen, sanne, nobody, PEOPLE, pictured, pictured2, daan } from "./people";

const nothing = () => {};
const CHANNELS: Choice[] = [{ id: 1, name: "general", icon: "hash" }, { id: 2, name: "money", icon: "lock" }, { id: 3, name: "website", icon: "hash" }];

const FOUND: Command[] = [
  { id: "u1", label: sanne.name, user: pictured, note: "@sanne" },
  { id: "u10", label: jeroen.name, user: jeroen, note: "@jeroen-van-oldenbarnevelt" },
  { id: "c8", label: "money", icon: "lock" },
];
const ACTIONS: Command[] = [{ id: "message", label: "New message", icon: "comment", keys: "Mod+Shift+K" }, { id: "system", label: "Use the system theme", icon: "screen" }];

function Palette() {
  const [text, setText] = useState("ne");
  return (
    <div className="w-140 max-w-full rounded-xl border bg-popover p-2 shadow-lg">
      <CommandList label="Channels, people and actions" groups={[{ label: "Channels and people", items: FOUND }, { label: "Actions", items: ACTIONS }]} value={text} onValueChange={setText} onPick={({ label }) => setText(label)}>
        <CommandInput label="Jump to or search" placeholder="Jump to or search" />
      </CommandList>
    </div>
  );
}

function Offered() {
  const [at, setAt] = useState(0);
  const people: Command[] = [...FOUND.slice(0, 2), { id: "u2", label: daan.name, user: pictured2, note: "not in this channel" }, { id: "u13", label: bot.name, user: bot, note: "@deploys-bot" }];
  return (
    <div className="w-100 max-w-full">
      <CompletionList id="offered" label="People" items={people} at={at} onAt={setAt} match="ne" onPick={nothing} />
    </div>
  );
}

function People({ start = [], ...props }: { start?: number[]; disabled?: boolean }) {
  const [value, setValue] = useState(start);
  return <Combobox many options={PEOPLE} placeholder="Name or handle" empty={nobody} value={value} onValueChange={setValue} {...props} />;
}

function OneChannel({ start = null }: { start?: number | null }) {
  const [value, setValue] = useState(start);
  return <Combobox options={CHANNELS} placeholder="Channel name" empty={(typed) => `No channel matches “${typed}”`} value={value} onValueChange={setValue} />;
}

/** Three toasts that stay. */
function Said() {
  const [toaster] = useState(newToaster);
  useEffect(() => {
    toaster.add({ id: "unsent", type: "error", title: "Message not sent in #a-channel-with-a-long-name-for-the-kit.", timeout: 0, data: { action: { label: "Open", run: nothing } } });
    toaster.add({ id: "left", title: "You left #random.", timeout: 0, data: { action: { label: "Undo", run: nothing } } });
    toaster.add({ id: "saved", title: "Saved.", timeout: 0 });
  }, [toaster]);
  return <ToastProvider toaster={toaster}><Toasts className="with-dialog:static" /></ToastProvider>; // the sheet beside it is drawn open too
}

/** `/kit/overlays`: what opens beside a control or says something, drawn open in its place. */
export default function Overlays() {
  return (
    <main className="mx-auto max-w-260 px-(--gutter) py-8 mt-[env(safe-area-inset-top)] mb-(--safe-bottom)">
      <h1 className="text-hero">Overlays</h1>
      <p className="mt-1 text-muted-foreground">What opens beside a control or says something. On a phone menus and popovers are sheets.</p>

      <Section title="Menu and popover">
        <ul className="grid gap-x-8 gap-y-8 sm:grid-cols-3">
          <Shown state="Actions"><Stage className="h-46 max-sm:h-88"><MessageMenu shown /></Stage></Shown>
          <Shown state="A choice"><Stage className="h-42 max-sm:h-80"><NotifyMenu shown /></Stage></Shown>
          <Shown state="Popover"><Stage className="h-30 max-sm:h-52"><Reactions shown /></Stage></Shown>
          <Shown state="Links with what is new, and a note">
            <Stage className="h-54 max-sm:h-96">
              <Menu open modal={false} trigger={<Button>Stroopwafel Software</Button>}>
                <MenuGroup label="Workspaces">
                  <MenuLink href="#one" current>Stroopwafel Software</MenuLink>
                  <MenuLink href="#two" unread count={2}>Canal Rowing Club</MenuLink>
                  <MenuLink href="#three" unread>Yacht Club</MenuLink>
                </MenuGroup>
                <MenuLine />
                <MenuItem icon="settings">Settings</MenuItem>
                <MenuLine />
                <MenuNote>moot 1.4.2</MenuNote>
              </Menu>
            </Stage>
          </Shown>
        </ul>
      </Section>

      <Section title="Command list">
        <ul className="flex flex-wrap items-start gap-x-8 gap-y-6">
          <Shown state="Palette"><Palette /></Shown>
          <Shown state="Completions"><Offered /></Shown>
        </ul>
      </Section>

      <Section title="Combobox">
        <ul className="grid gap-x-8 gap-y-6 sm:grid-cols-3">
          {/* The picture has its list open. */}
          <li className="min-h-44 max-sm:min-h-54"><Field label="People to add"><People /></Field></li>
          <Shown state="Many, chosen"><Field label="People"><People start={[2, 10, 12]} /></Field></Shown>
          <Shown state="Many, disabled"><Field label="People" disabled><People start={[2]} /></Field></Shown>
          <Shown state="One"><Field label="Channel"><OneChannel /></Field></Shown>
          <Shown state="One, chosen"><Field label="Channel" hint="Where its messages go."><OneChannel start={1} /></Field></Shown>
          <Shown state="One, error"><Field label="Channel" error="Pick a channel."><OneChannel /></Field></Shown>
        </ul>
      </Section>

      <Section title="Tooltip">
        <Row>
          {/* With a provider of their own: beside an open tooltip every other one comes at once. */}
          <TooltipProvider>
            <li className="px-4 pt-10"><Tooltip text="Reply in thread" open><Button icon="comment">Reply</Button></Tooltip></li>
            <li className="px-4 pt-10"><Tooltip text="Search messages" keys="Mod+F" open><Button icon="search">Search</Button></Tooltip></li>
          </TooltipProvider>
        </Row>
      </Section>

      <Section title="Toast">
        <Said />
      </Section>

      <Section title="Page bar">
        <div className="flex flex-col gap-4">
          <PageBar kind="warn" busy>Reconnecting…</PageBar>
          <PageBar kind="warn" action={{ label: "Try now", run: nothing }}>Can’t reach moot. Trying again in 8 s.</PageBar>
          <PageBar action={{ label: "Reload", run: nothing }}>moot was updated.</PageBar>
        </div>
      </Section>

      <Section title="Notice">
        <div className="flex max-w-100 flex-col gap-4">
          <FormNotice>You were signed out. Sign in to go on.</FormNotice>
          <FormNotice kind="error">No passkey was used. Try again, or see below.</FormNotice>
          <FormNotice kind="error">That didn’t work. Try again.<RequestNumber number="7k2m9xqd" /></FormNotice>
          <OnlyHere />
        </div>
      </Section>

      {/* A phone's only: wider than that nothing opens one. */}
      <section className="mt-12 sm:hidden">
        <h2 className="mb-4 text-title">Sheet</h2>
        <Stage className="h-80">
          <Sheet label="Message by Daan Visser" open modal={false}>
            <p className="font-semibold">Daan Visser</p>
            <p className="text-xs text-faint">Monday, 2 March, 09:20<br />Edited 09:25</p>
            <p className="mt-3 pb-4">The new dashboard is on staging.</p>
          </Sheet>
        </Stage>
      </section>
    </main>
  );
}
