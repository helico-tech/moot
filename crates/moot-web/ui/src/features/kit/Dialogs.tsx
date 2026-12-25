import { type ComponentProps, useState } from "react";
import { Button } from "@/components/ui/button";
import { Combobox } from "@/components/ui/combobox";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { Menu, MenuItem, MenuLine, MenuRadio } from "@/components/ui/menu";
import { Popover } from "@/components/ui/popover";
import { Sheet } from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";
import { toast, Toasts } from "@/components/ui/toast";
import { Row } from "./parts";
import { nobody, PEOPLE } from "./people";

const LEVELS = [{ value: "all", label: "Every message" }, { value: "mentions", label: "Mentions" }, { value: "none", label: "Nothing" }];
const MESSAGE = "The new front rack is in. Have a look when you can: it fits both old frames and the cargo bike. There are four more in the cellar, for whoever wants to try one this week, before we order the rest.";

/** A server takes a moment too. */
const soon = () => new Promise((then) => setTimeout(then, 300));

type Asks = Pick<ComponentProps<typeof Dialog>, "trigger" | "open" | "onOpenChange">;

function DeleteMessage({ trigger, open, onOpenChange }: Asks) {
  const [sending, setSending] = useState(false);
  const remove = async () => { setSending(true); await soon(); setSending(false); onOpenChange?.(false); };
  return (
    <Dialog
      kind="confirm"
      title="Delete this message?"
      text="It goes away for everyone."
      trigger={trigger}
      open={open}
      onOpenChange={onOpenChange}
      buttons={<><DialogClose /><Button variant="danger" loading={sending} onClick={remove}>Delete</Button></>}
    >
      <p title={MESSAGE} className="line-clamp-3 border-l-3 border-input pl-3 text-base text-muted-foreground">{MESSAGE}</p>
    </Dialog>
  );
}

/** Open in its place when `shown`; otherwise it works as in the app. */
export function MessageMenu({ shown = false }: { shown?: boolean }) {
  const [asks, setAsks] = useState(false);
  return (
    <>
      <Menu {...(shown && { open: true, modal: false })} trigger={<IconButton icon="more" label="More" variant="outline" />}>
        <MenuItem icon="copy">Copy text</MenuItem>
        <MenuItem icon="link">Copy link</MenuItem>
        <MenuItem icon="edit" disabled>Edit</MenuItem>
        <MenuLine />
        <MenuItem icon="trash" danger onClick={() => setAsks(true)}>Delete</MenuItem>
      </Menu>
      <DeleteMessage open={asks} onOpenChange={setAsks} />
    </>
  );
}

export function NotifyMenu({ shown = false }: { shown?: boolean }) {
  const [level, setLevel] = useState("mentions");
  return (
    <Menu {...(shown && { open: true, modal: false })} trigger={<IconButton icon={level === "none" ? "bell-off" : "bell"} label="Notifications" variant="outline" />}>
      <MenuRadio label="Notify me about" options={LEVELS} value={level} onValueChange={setLevel} />
    </Menu>
  );
}

export const Reactions = ({ shown = false }: { shown?: boolean }) => (
  <Popover {...(shown && { open: true })} align="start" label="Reactions" trigger={<Button>Who reacted</Button>}>
    <p className="font-medium">Tom, Priya and you</p>
    <p className="mt-1 text-muted-foreground">reacted with 🎉</p>
  </Popover>
);

function NewChannel() {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [error, setError] = useState<string>();
  const [sending, setSending] = useState(false);
  const write = (name: string) => { setName(name); setError(undefined); };
  const create = async () => {
    const free = name.trim() !== "website";
    if (!name.trim()) { setError("Enter a name."); return false; }
    setSending(true);
    await soon();
    setSending(false);
    if (free) setOpen(false);
    else setError("There is already a channel called #website.");
    return free;
  };
  return (
    <>
      <Button onClick={() => { write("website"); setOpen(true); }}>New channel</Button>
      <Dialog
        title="New channel"
        open={open}
        onOpenChange={setOpen}
        onSubmit={create}
        buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create channel</Button></>}
      >
        <Field label="Name" error={error}><Input prefix="#" value={name} onValueChange={write} /></Field>
        <Field label="Topic (optional)" hint="What is this channel for?"><Input /></Field>
        <Switch label="Private" hint="Only people you add can find and read it." />
      </Dialog>
    </>
  );
}

function NewMessage() {
  const [open, setOpen] = useState(false);
  const [people, setPeople] = useState<number[]>([]);
  const [error, setError] = useState<string>();
  const change = (opens: boolean) => { setOpen(opens); setPeople([]); setError(undefined); };
  const send = () => {
    if (people.length === 0) { setError("Pick at least one person."); return false; }
    setOpen(false);
    toast(`Opened with ${PEOPLE.filter(({ id }) => people.includes(id)).map(({ name }) => name).join(", ")}.`);
    return true;
  };
  return (
    <Dialog
      title="New message"
      trigger={<Button>New message</Button>}
      open={open}
      onOpenChange={change}
      onSubmit={send}
      buttons={<Button type="submit" variant="primary">Open</Button>}
    >
      <Field label="To" error={error}><Combobox many options={PEOPLE} placeholder="Name or handle" empty={nobody} value={people} onValueChange={(next) => { setPeople(next); setError(undefined); }} /></Field>
    </Dialog>
  );
}

/** `/kit/dialogs`: what opens on top of the page, each behind its button, to try with the mouse, the keyboard and a finger. */
export default function Dialogs() {
  const [asks, setAsks] = useState(false);
  return (
    <main className="mx-auto max-w-260 px-(--gutter) py-8">
      <Toasts className="fixed inset-x-0 top-2" />
      <h1 className="text-hero">Dialogs</h1>
      <p className="mt-1 mb-8 text-muted-foreground">What opens on top of the page. On a phone everything but a toast is a sheet.</p>
      <Row>
        <li><NewChannel /></li>
        <li><NewMessage /></li>
        <li><DeleteMessage trigger={<Button>Delete message</Button>} open={asks} onOpenChange={setAsks} /></li>
        <li>
          <Sheet label="Message by Tom Becker" trigger={<Button>Sheet</Button>}>
            <p className="pb-4">The new front rack is in.</p>
          </Sheet>
        </li>
      </Row>
      <Row>
        <li><MessageMenu /></li>
        <li><NotifyMenu /></li>
        <li><Reactions /></li>
      </Row>
      <Row>
        <li><Button onClick={() => toast("Saved.")}>Say something</Button></li>
        <li><Button onClick={() => toast("That didn’t work. Try again.", { kind: "error" })}>Say an error</Button></li>
        <li><Button onClick={() => toast("You left #random.", { action: { label: "Undo", run: () => toast("You are back in #random.") } })}>Leave #random</Button></li>
      </Row>
    </main>
  );
}
