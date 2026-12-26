import { useState } from "react";
import { Button, type ButtonProps } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { CopyField } from "@/components/ui/copy-field";
import { Field } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { Input, SearchInput } from "@/components/ui/input";
import { Kbd } from "@/components/ui/kbd";
import { OutLink } from "@/components/ui/out-link";
import { PasswordInput } from "@/components/ui/password-input";
import { Progress } from "@/components/ui/progress";
import { RadioGroup } from "@/components/ui/radio-group";
import { Segmented } from "@/components/ui/segmented";
import { Select } from "@/components/ui/select";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { Tooltip, TooltipProvider } from "@/components/ui/tooltip";
import { Grid, Row, Section, Shown, Stage, STATES } from "./parts";

const ROLES = [{ value: "member", label: "Member" }, { value: "admin", label: "Admin" }, { value: "owner", label: "Owner", disabled: true }];
const NOTIFY = [
  { value: "mentions", label: "Mentions, direct messages and my threads" },
  { value: "all", label: "Every message", hint: "Also from channels where nobody writes to you." },
  { value: "none", label: "Nothing" },
];
const EVERY = [{ value: "all", label: "Every message" }];
const SORTS = [{ value: "new", label: "Newest" }, { value: "name", label: "Name" }];
const THEMES = [
  { value: "system", label: "System", icon: "screen" },
  { value: "light", label: "Light", icon: "sun" },
  { value: "dark", label: "Dark", icon: "moon" },
] as const;
const LINK = "https://chat.harbourbikes.example/invite#mti_not-a-real-invite-code";
const COMMAND = "claude mcp add --transport http moot https://chat.harbourbikes.example/mcp \\\n  --header \"Authorization: Bearer mtp_not-a-real-token\"";

const TOO_LONG = "The new shop on the website: what goes where, who writes the texts, and when each page goes live. Pictures go to Priya first. Prices come from the list in the workshop, and only from there. Whoever changes one says so here on the same day, so that the shop, the website and the invoices never say three different things about one bike.";

const BUTTONS: [NonNullable<ButtonProps["variant"]>, string][] = [
  ["primary", "Create channel"], ["secondary", "Cancel"], ["ghost", "Try again"], ["danger", "Delete"],
];

function Picked({ start = null, ...props }: { start?: string | null; disabled?: boolean; modal?: boolean }) {
  const [value, setValue] = useState(start);
  return <Select options={ROLES} value={value} onValueChange={setValue} placeholder="Pick a role" {...props} />;
}

function Search({ start, disabled }: { start: string; disabled?: boolean }) {
  const [value, setValue] = useState(start);
  return <Field label="Search" disabled={disabled}><SearchInput placeholder="Words in any channel" value={value} onValueChange={setValue} /></Field>;
}

/** `/kit/controls`: every button and field, in every variant, size and state. */
export default function Controls() {
  return (
    <main className="mx-auto max-w-260 px-(--gutter) py-8">
      <h1 className="text-hero">Controls</h1>
      <p className="mt-1 text-muted-foreground">Every button and field, in every variant, size and state.</p>

      <Section title="Button">
        {BUTTONS.map(([variant, label]) => (
          <Row key={variant}>
            {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Button variant={variant}>{label}</Button></Shown>)}
            <Shown state="Disabled"><Button variant={variant} disabled>{label}</Button></Shown>
            <Shown state="Loading"><Button variant={variant} loading>{label}</Button></Shown>
          </Row>
        ))}
        {(["sm", "md", "lg"] as const).map((size) => (
          <Row key={size}>
            <Shown state={size}><Button size={size}>Add people</Button></Shown>
            <Shown state={`${size}, icon`}><Button size={size} icon="plus">Add people</Button></Shown>
            <Shown state={`${size}, loading`}><Button size={size} loading>Add people</Button></Shown>
            <Shown state={`${size}, icon, loading`}><Button size={size} icon="plus" loading>Add people</Button></Shown>
          </Row>
        ))}
      </Section>

      <Section title="Link to another site">
        <Row>
          <li><OutLink href="https://github.com/helico-tech/moot#readme">Documentation</OutLink></li>
        </Row>
      </Section>

      <Section title="Icon button">
        {(["ghost", "outline", "primary"] as const).map((variant) => (
          <Row key={variant}>
            {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><IconButton variant={variant} icon="send" label="Send" /></Shown>)}
            <Shown state="Disabled"><IconButton variant={variant} icon="send" label="Send" disabled /></Shown>
            <Shown state="Loading"><IconButton variant={variant} icon="send" label="Send" loading /></Shown>
          </Row>
        ))}
        <Row>
          {(["ghost", "outline", "primary"] as const).map((variant) => (
            <Shown key={variant} state={`sm, ${variant}`}><IconButton variant={variant} icon="send" label="Send" size="sm" /></Shown>
          ))}
        </Row>
      </Section>

      <Section title="Input">
        <Grid>
          {STATES.filter(([, look]) => look !== "active").map(([state, look]) => (
            <Shown key={state} state={state} look={look}><Field label="Your name"><Input placeholder="Mia Larsen" /></Field></Shown>
          ))}
          <Shown state="Filled"><Field label="Your name"><Input defaultValue="Mia Larsen" /></Field></Shown>
          <Shown state="Disabled"><Field label="Your name" disabled><Input defaultValue="Mia Larsen" /></Field></Shown>
          <Shown state="Prefix, hint"><Field label="Handle" hint="You sign in with it, and people use it to mention you: @mia"><Input prefix="@" defaultValue="mia" /></Field></Shown>
          <Shown state="Prefix, error"><Field label="Name" error="There is already a channel called #website."><Input prefix="#" defaultValue="website" /></Field></Shown>
          <Shown state="Search"><Search start="" /></Shown>
          <Shown state="Search, filled"><Search start="invoice" /></Shown>
          <Shown state="Search, disabled"><Search start="invoice" disabled /></Shown>
          <Shown state="Button at the end"><Field label="Status"><Input defaultValue="At the workshop" suffix={<IconButton icon="smile" label="Add an emoji" size="sm" />} /></Field></Shown>
          <Shown state="lg"><Field label="Workspace name"><Input size="lg" defaultValue="Harbour Bikes" /></Field></Shown>
          <Shown state="lg, prefix"><Field label="Handle"><Input size="lg" prefix="@" defaultValue="mia" /></Field></Shown>
          <Shown state="lg, before"><Field label="Address"><Input size="lg" before="localhost:8484/" defaultValue="harbour-bikes" /></Field></Shown>
        </Grid>
      </Section>

      <Section title="Password input">
        <Grid>
          <Shown state="md"><Field label="Current password"><PasswordInput autoComplete="current-password" defaultValue="tidewater-lamp" /></Field></Shown>
          {STATES.filter(([, look]) => look === "hover" || look === "focus").map(([state, look]) => (
            <Shown key={state} state={state} look={look}><Field label="Current password"><PasswordInput autoComplete="current-password" defaultValue="tidewater-lamp" /></Field></Shown>
          ))}
          <Shown state="lg, hint"><Field label="Password" hint="At least 10 characters."><PasswordInput size="lg" autoComplete="new-password" /></Field></Shown>
          <Shown state="lg, error"><Field label="Password" error="Use at least 10 characters."><PasswordInput size="lg" autoComplete="new-password" defaultValue="lamp" /></Field></Shown>
          <Shown state="Disabled"><Field label="Password"><PasswordInput disabled autoComplete="current-password" defaultValue="tidewater-lamp" /></Field></Shown>
        </Grid>
      </Section>

      <Section title="Text area">
        <Grid>
          {STATES.filter(([, look]) => look !== "active").map(([state, look]) => (
            <Shown key={state} state={state} look={look}><Field label="Topic"><Textarea placeholder="What is this channel for?" /></Field></Shown>
          ))}
          <Shown state="Grown"><Field label="Topic"><Textarea defaultValue="The new shop on the website: what goes where, who writes the texts, and when each page goes live. Pictures go to Priya first." /></Field></Shown>
          <Shown state="Error"><Field label="Topic" error="Use at most 300 characters."><Textarea defaultValue={TOO_LONG} /></Field></Shown>
          <Shown state="Disabled"><Field label="Topic" disabled><Textarea defaultValue="The new shop on the website" /></Field></Shown>
        </Grid>
      </Section>

      <Section title="Select">
        <Grid>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Field label="Role"><Picked start="member" /></Field></Shown>)}
          <Shown state="Nothing picked"><Field label="Role"><Picked /></Field></Shown>
          <Shown state="Nothing picked, pressed" look="active"><Field label="Role"><Picked /></Field></Shown>
          <Shown state="Disabled"><Field label="Role"><Picked start="member" disabled /></Field></Shown>
          <Shown state="Error"><Field label="Role" error="Pick a role."><Picked /></Field></Shown>
          {/* The picture has its list open. Not modal: the scan can then still reach the rest of the page. */}
          <li><Stage className="h-44 max-sm:h-80"><Field label="Role for new people"><Picked start="member" modal={false} /></Field></Stage></li>
        </Grid>
      </Section>

      <Section title="Check box">
        <Row>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Checkbox label="Pictures" /></Shown>)}
          <Shown state="Disabled"><Checkbox label="Pictures" disabled /></Shown>
          <Shown state="Error"><Field error="Pick at least one."><Checkbox label="Pictures" /></Field></Shown>
        </Row>
        <Row>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Checkbox label="Pictures" defaultChecked /></Shown>)}
          <Shown state="Disabled"><Checkbox label="Pictures" disabled defaultChecked /></Shown>
          <Shown state="With a hint"><Checkbox label="Pictures" defaultChecked hint="Also the ones in threads." /></Shown>
        </Row>
      </Section>

      <Section title="Switch">
        <Row>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Switch label="Private" /></Shown>)}
          <Shown state="Disabled"><Switch label="Private" disabled /></Shown>
        </Row>
        <Row>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Switch label="Private" defaultChecked /></Shown>)}
          <Shown state="Disabled"><Switch label="Private" disabled defaultChecked /></Shown>
          <Shown state="With a hint"><Switch label="Private" defaultChecked hint="Only people you add can find and read it." /></Shown>
        </Row>
      </Section>

      <Section title="Radio group">
        <Row>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><RadioGroup aria-label="Notify me about" options={EVERY} /></Shown>)}
          <Shown state="Disabled"><RadioGroup aria-label="Notify me about" disabled options={EVERY} /></Shown>
        </Row>
        <Row>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><RadioGroup aria-label="Notify me about" defaultValue="all" options={EVERY} /></Shown>)}
          <Shown state="Disabled"><RadioGroup aria-label="Notify me about" disabled defaultValue="all" options={EVERY} /></Shown>
        </Row>
        <Row>
          <Shown state="In a field"><Field label="Notify me about"><RadioGroup defaultValue="mentions" options={NOTIFY} /></Field></Shown>
          <Shown state="Error"><Field label="Notify me about" error="Pick one."><RadioGroup options={NOTIFY.slice(1)} /></Field></Shown>
        </Row>
      </Section>

      <Section title="Segmented">
        {/* On a phone as wide as the page, as its fields are: then it is as wide as they. */}
        <Row className="max-sm:*:w-full">
          <Shown state="Three, icons"><Field label="Theme"><Segmented defaultValue="system" options={[...THEMES]} /></Field></Shown>
          {STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><Field label="Sort by"><Segmented defaultValue="new" options={SORTS} /></Field></Shown>)}
          <Shown state="Disabled"><Field label="Sort by"><Segmented disabled defaultValue="new" options={SORTS} /></Field></Shown>
          <Shown state="Error"><Field label="Sort by" error="Pick one."><Segmented options={SORTS} /></Field></Shown>
        </Row>
      </Section>

      <Section title="Copy field">
        <ul className="grid gap-x-8 gap-y-6 sm:grid-cols-2">
          <Shown state="At rest"><CopyField label="Invite link" value={LINK} /></Shown>
          <Shown state="Copied, for 2 seconds"><CopyField label="Invite link" value={LINK} says="copied" /></Shown>
          <Shown state="Copying failed: the text is selected"><CopyField label="Invite link" value={LINK} says="press" /></Shown>
          <Shown state="Block"><CopyField label="Command for Claude Code" value={COMMAND} block /></Shown>
        </ul>
      </Section>

      <Section title="Tooltip and shortcut">
        <Row>
          {/* With a provider of their own: beside an open tooltip every other one comes at once. */}
          <TooltipProvider>
            <li className="pt-10"><Tooltip text="Create a channel" open><Button icon="plus">Channel</Button></Tooltip></li>
            <li className="pt-10"><Tooltip text="Jump to…" keys="Mod+K" open><Button icon="search">Jump</Button></Tooltip></li>
          </TooltipProvider>
          <li className="flex items-end gap-4 pt-10 pb-1.5"><Kbd keys="Mod+K" /><Kbd keys="Mod+Shift+K" /><Kbd keys="Alt+Shift+Down" /></li>
        </Row>
      </Section>

      <Section title="Progress and spinner">
        <Grid>
          <Shown state="Just started"><Progress label="Uploading frame-plan.pdf" value={4} /></Shown>
          <Shown state="Under way"><Progress label="Uploading photo.png" value={60} /></Shown>
          <Shown state="Done"><Progress label="Uploading notes.txt" value={100} /></Shown>
          <Shown state="14 and 20"><span className="flex items-center gap-4"><Spinner /><Spinner size={20} /></span></Shown>
        </Grid>
      </Section>
    </main>
  );
}
