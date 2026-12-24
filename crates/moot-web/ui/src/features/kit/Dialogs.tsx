import { useState } from "react";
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
const DELETE = { title: "Delete this message?", text: "It goes away for everyone." };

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
      <Dialog kind="confirm" {...DELETE} open={asks} onOpenChange={setAsks} buttons={<><DialogClose /><Button variant="danger" onClick={() => setAsks(false)}>Delete</Button></>} />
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
    <p className="mt-1 text-muted-foreground">reacted with :tada:</p>
  </Popover>
);

function NewChannel() {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string>();
  const [sending, setSending] = useState(false);
  const create = () => {
    setSending(true);
    setTimeout(() => { setSending(false); setError("There is already a channel called #website."); }, 300); // a server takes a moment too
  };
  return (
    <>
      <Button onClick={() => { setError(undefined); setOpen(true); }}>New channel</Button>
      <Dialog
        title="New channel"
        open={open}
        onOpenChange={setOpen}
        onSubmit={create}
        buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create channel</Button></>}
      >
        <Field label="Name" error={error}><Input prefix="#" defaultValue="website" /></Field>
        <Field label="Topic (optional)" hint="What is this channel for?"><Input /></Field>
        <Switch label="Private" hint="Only people you add can find and read it." />
      </Dialog>
    </>
  );
}

function NewMessage() {
  const [open, setOpen] = useState(false);
  const [people, setPeople] = useState<number[]>([]);
  return (
    <Dialog
      title="New message"
      trigger={<Button>New message</Button>}
      open={open}
      onOpenChange={setOpen}
      onSubmit={() => { setOpen(false); toast(`Opened with ${PEOPLE.filter(({ id }) => people.includes(id)).map(({ name }) => name).join(", ")}.`); }}
      buttons={<Button type="submit" variant="primary">Open</Button>}
    >
      <Field label="To"><Combobox many options={PEOPLE} placeholder="Name or handle" empty={nobody} value={people} onValueChange={setPeople} /></Field>
    </Dialog>
  );
}

/** `/kit/dialogs`: what opens on top of the page, each behind its button, to try with the mouse, the keyboard and a finger. */
export default function Dialogs() {
  return (
    <main className="mx-auto max-w-260 px-(--gutter) py-8">
      <Toasts className="fixed inset-x-0 top-2" />
      <h1 className="text-hero">Dialogs</h1>
      <p className="mt-1 mb-8 text-muted-foreground">What opens on top of the page. On a phone everything but a toast is a sheet.</p>
      <Row>
        <li><NewChannel /></li>
        <li><NewMessage /></li>
        <li><Dialog kind="confirm" {...DELETE} trigger={<Button>Delete message</Button>} buttons={<><DialogClose /><Button variant="danger">Delete</Button></>} /></li>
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
