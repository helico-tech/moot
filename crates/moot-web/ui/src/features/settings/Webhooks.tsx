import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { ApiError, call, type Input as InputOf, type Output, type Schema } from "@/api/client";
import { said, sorry, whyNone } from "@/api/failed";
import { ACCOUNT, type Mine } from "@/app/account";
import { runsIt, useBoot } from "@/app/boot";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { Combobox } from "@/components/ui/combobox";
import { CopyField } from "@/components/ui/copy-field";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { OutLink } from "@/components/ui/out-link";
import { usePasskeyAgain } from "@/features/auth/Again";
import { Ask } from "@/features/channels/Ask";
import { channelIcon, useChannels } from "@/features/conversation/channels";
import { openedFrom } from "@/lib/focus";
import { shortMoment } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { useStill } from "@/lib/still";
import { Content } from "./Content";
import { AboutWebhooks, WebhooksSkeleton } from "./WebhooksSkeleton";

type Webhook = Schema<"Webhook">;
type Kind = Webhook["kind"];

const WEBHOOKS = ["webhook.list"] as const, START = "new-webhook";

/** Never show an address, what the receiver answered, or a code in place of a sentence. */
function why(reason: string | null) {
  switch (reason) {
    case "invalid": return "The post was not in the right form.";
    case "too_large": return "The post was too large.";
    case "forbidden": case "not_found": return "The bot can’t post in this channel.";
    case "conflict": return "The channel is archived or the post conflicts with an earlier one.";
    case "timeout": return "The receiver took too long to answer.";
    case "connect": return "Couldn’t reach the receiver.";
    case "tls": return "Couldn’t make a secure connection.";
    case "status": return "The receiver refused the event.";
    case "no_host": return "Couldn’t find the host.";
    case "not_allowed": return "The server can’t send to this address.";
    case "broken_key": case "no_address": return "Make a new webhook.";
    default: return "Ask the person who runs moot to check the log.";
  }
}

function Delivery({ arrived_at, failed_at, reason, waiting, last_hour }: Webhook) {
  const failed = failed_at !== null && (arrived_at === null || failed_at > arrived_at);
  return (
    <>
      {arrived_at === null ? "Nothing has arrived yet" : `Last arrived ${shortMoment(arrived_at)}`}
      {arrived_at !== null && ` · ${last_hour.toLocaleString("en-GB")} in the last hour`}
      {waiting > 0 && ` · ${waiting.toLocaleString("en-GB")} waiting`}
      {failed_at !== null && <span className={failed ? "block text-destructive" : "block"}>Last failed {shortMoment(failed_at)}. {why(reason)}</span>}
    </>
  );
}

/** `/settings/webhooks`, for admins: where other tools post into a channel, and where moot sends its events. */
export function Webhooks() {
  const boot = useBoot(), qc = useQueryClient(), phone = usePhone();
  // No event tells of them: they are read again when the tab is shown.
  const { data, error, refetch } = useQuery({ queryKey: WEBHOOKS, queryFn: ({ signal }) => call("webhook.list", {}, signal), refetchOnWindowFocus: "always" });
  const mine = (id: number | null) => boot.channels.some((channel) => channel.id === id);
  const { channels, loaded } = useChannels(data?.items.some(({ kind, channel_id }) => kind === "incoming" && !mine(channel_id)) ?? false);
  const [wanted, setWanted] = useState<{ kind: Kind; key: number }>(), [makes, setMakes] = useState(false), [one, setOne] = useState<Webhook>(), [asks, setAsks] = useState(false);
  // An item of a menu is gone by then, and the button of the menu had the focus before. A row that has gone took its button along.
  const opener = useRef<Element>(null), start = () => document.getElementById(START), back = () => openedFrom(opener.current) ?? start();

  if (!data) return error ? (
    <EmptyState
      icon="warning"
      title="Can’t load the webhooks"
      text={whyNone(error)}
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
    />
  ) : <WebhooksSkeleton />;

  const make = (kind: Kind) => () => { setWanted({ kind, key: (wanted?.key ?? 0) + 1 }); setMakes(true); };
  const button = (
    <Menu trigger={<Button id={START} variant="primary" icon="plus">New webhook</Button>}>
      <MenuItem onClick={make("incoming")}>Incoming webhook</MenuItem>
      <MenuItem onClick={make("outgoing")}>Outgoing webhook</MenuItem>
    </Menu>
  );
  const remove = async ({ id }: Webhook) => {
    await call("webhook.delete", { webhook_id: id, sure: true });
    qc.setQueryData<Output<"webhook.list">>(WEBHOOKS, (list) => list && { ...list, items: list.items.filter((one) => one.id !== id) });
  };

  const maker = (one: Webhook) => boot.users.find(({ id }) => id === one.created_by);
  /** Tells two apart that have the same name, or the same host. */
  const made = (one: Webhook) => `Made by ${one.created_by === boot.me.user.id ? "you" : (maker(one)?.name ?? "somebody")}, ${shortMoment(one.created_at)}`;
  const row = (one: Webhook) => {
    const by = maker(one), channel = channels.find(({ id }) => id === one.channel_id), bot = boot.users.find(({ id }) => id === one.user_id);
    const incoming = one.kind === "incoming", { name: title } = one;
    // Who gave an outgoing one no name finds its host there.
    const place = incoming ? channel && `#${channel.name} · ` : one.host !== title && `${one.host} · `;
    // The server says nothing of a private channel that you are not in but its id.
    const text = !incoming ? `${place || ""}${made(one)}` : channel ? `#${channel.name}` : loaded || mine(one.channel_id) ? "In a private channel" : " ";
    // They know its address, or its secret.
    const wrong = by && (!runsIt(by) || by.deactivated_at !== null) ? `${place || ""}Stopped, because ${by.name} is no longer an admin. Make a new one.` : undefined;
    const named = `${title}, ${wrong ?? text}`; // two can have the same name
    const ask = ({ currentTarget }: MouseEvent) => { opener.current = phone ? document.getElementById(`webhook-${one.id}`) : currentTarget; setOne(one); setAsks(true); };
    return (
      <ListRow
        key={one.id}
        focusAfterRemove={start}
        start={incoming && <Avatar user={bot ?? { id: one.id, name: one.name, kind: "bot" }} />}
        title={title}
        whole={!incoming} // whose a host is stands at its end
        text={text}
        wrong={wrong}
        detail={<Delivery {...one} />}
        actions={phone ? (
          <Menu align="end" trigger={<IconButton id={`webhook-${one.id}`} icon="more" label={`More about ${named}`} />}>
            <MenuTitle title={title} text={wrong ?? text} />
            <MenuItem icon="trash" danger onClick={ask}>Delete</MenuItem>
          </Menu>
        ) : <Button size="sm" aria-label={`Delete ${named}`} onClick={ask}>Delete</Button>}
      />
    );
  };
  const group = (title: string, kind: Kind) => {
    const items = data.items.filter((one) => one.kind === kind);
    return items.length > 0 && (
      <section className="mt-6">
        <h2 className="mb-2 text-sm font-semibold">{title}</h2>
        <ul aria-label={title} className="-mx-2">{items.map(row)}</ul>
      </section>
    );
  };
  return (
    <>
      {data.items.length === 0 ? <EmptyState icon="webhook" title="No webhooks yet" text="Let another tool post into a channel, or send moot’s events to an address." action={button} /> : (
        <Content>
          <AboutWebhooks />
          {button}
          {group("Incoming", "incoming")}
          {group("Outgoing", "outgoing")}
        </Content>
      )}
      {/* Another key each time: it starts anew. */}
      {wanted?.kind === "incoming" && <NewIncoming key={wanted.key} open={makes} setOpen={setMakes} back={start} />}
      {wanted?.kind === "outgoing" && <NewOutgoing key={wanted.key} open={makes} setOpen={setMakes} back={start} />}
      {one && (
        <Ask
          title={`Delete “${one.name}”?`}
          text={one.kind === "incoming" ? "Its address stops working at once." : `${made(one)}. Events are no longer sent to ${one.host}.`}
          verb="Delete"
          open={asks}
          onClose={() => setAsks(false)}
          onYes={() => remove(one)}
          back={back}
        />
      )}
    </>
  );
}

type Props = { open: boolean; setOpen: (open: boolean) => void; back: () => Element | null };

/** Which field is wrong, and how. */
type Wrong = Partial<Record<"name" | "channel" | "url", string>>;

function NewIncoming(props: Props) {
  const { channels } = useBoot(), [name, setName] = useState(""), [channel, setChannel] = useState<number | null>(null);
  const into = channels.filter(({ kind, me, archived_at }) => kind !== "dm" && me && archived_at === null).sort((a, b) => a.name!.localeCompare(b.name!));
  return (
    <NewWebhook
      {...props}
      title="New incoming webhook"
      input={{ kind: "incoming", name, channel }}
      check={() => ({ ...(!name.trim() && { name: "Enter a name." }), ...(channel === null && { channel: "Pick a channel." }) })}
      made={({ post_url: url }) => (
        <>
          <CopyField named label="Address" value={url!} />
          <p>Copy it now. You won’t see it again.</p>
          <div className="flex flex-col gap-2 border-t pt-4">
            <p>To try it, run this:</p>
            <CopyField block label="Command" value={`curl -d '{"text": "Hello"}' ${url}`} />
          </div>
          <p>Keep this address secret: whoever has it can post. There is no signature to check.</p>
        </>
      )}
    >
      {(wrong) => (
        <>
          <Field label="Name" error={wrong.name}><Input autoComplete="off" value={name} onValueChange={setName} /></Field>
          <Field label="Channel" hint="Where its messages go." error={wrong.channel}>
            <Combobox
              options={into.map((one) => ({ id: one.id, name: one.name!, icon: channelIcon(one) }))}
              placeholder="Channel name"
              empty={(typed) => `No channel called “${typed.trim()}”`}
              value={channel}
              onValueChange={setChannel}
            />
          </Field>
        </>
      )}
    </NewWebhook>
  );
}

function NewOutgoing(props: Props) {
  const [url, setUrl] = useState(""), [name, setName] = useState("");
  return (
    <NewWebhook
      {...props}
      title="New outgoing webhook"
      input={{ kind: "outgoing", url, name: name.trim() || null }}
      check={() => ({ ...(!url.trim() && { url: "Enter an address." }) })}
      made={({ secret }) => (
        <>
          <CopyField named label="Signing secret" value={secret!} />
          <p>Copy it now. You won’t see it again.</p>
          <div className="flex flex-col gap-2 border-t pt-4">
            <p>With it, the program at that address checks that an event is from moot. Give a library for Standard Webhooks this secret, the body as it came, and three headers:</p>
            <p className="flex flex-wrap gap-2"><Code>webhook-id</Code> <Code>webhook-timestamp</Code> <Code>webhook-signature</Code></p>
          </div>
          <div className="flex text-sm"><OutLink href="https://www.standardwebhooks.com">What Standard Webhooks is</OutLink></div>
        </>
      )}
    >
      {(wrong) => (
        <>
          <Field label="Address" hint="It gets everything that happens in public channels." error={wrong.url}>
            <Input type="url" autoComplete="off" value={url} onValueChange={setUrl} />
          </Field>
          <Field label="Name (optional)" error={wrong.name}><Input autoComplete="off" value={name} onValueChange={setName} /></Field>
        </>
      )}
    </NewWebhook>
  );
}

type NewProps = Props & {
  title: string;
  input: InputOf<"webhook.create">;
  /** What is wrong with it before it is sent. */
  check: () => Wrong;
  /** What is shown once. */
  made: (made: Schema<"NewWebhook">) => ReactNode;
  children: (wrong: Wrong) => ReactNode;
};

/** Asks, makes it, and shows once what it is used with. When a passkey is asked for in between, that takes its place. */
function NewWebhook({ open, setOpen, back, title, input, check, made: show, children }: NewProps) {
  const qc = useQueryClient(), [made, setMade] = useState<Schema<"NewWebhook">>(), [wrong, setWrong] = useState<Wrong>({}), [failure, setFailure] = useState<ReactNode>();
  const [sending, setSending] = useState(false), waits = useStill(open);
  const { fresh, dialog } = usePasskeyAgain(qc.getQueryData<Mine>(ACCOUNT)!.account.id, back);
  // The button that made it is gone.
  const shown = useRef<HTMLDivElement>(null);
  useEffect(() => { if (made && open) shown.current?.querySelector("button")?.focus(); }, [made, open]);

  const create = async () => {
    const found = check(), still = waits();
    setFailure(undefined);
    setWrong(found);
    if (Object.keys(found).length > 0) return false;
    setSending(true);
    try {
      const made = await fresh(async () => {
        const made = await call("webhook.create", input);
        void qc.invalidateQueries({ queryKey: WEBHOOKS }); // also when nobody waits for it any more: then it can be deleted
        return made;
      }, still, () => setOpen(false));
      if (made) { setMade(made); setOpen(true); }
    } catch (error) {
      if (!still()) sorry(error);
      else if (error instanceof ApiError && (error.field === "name" || error.field === "channel" || error.field === "url")) setWrong({ [error.field]: error.message });
      else setFailure(said(error));
    }
    if (still()) setSending(false);
    return false; // it can be sent again
  };
  return (
    <>
      <Dialog
        title={title}
        open={open}
        onOpenChange={setOpen}
        onSubmit={create}
        once={made !== undefined}
        back={back}
        buttons={made ? <DialogClose>Done</DialogClose> : <><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create</Button></>}
      >
        {failure && <FormNotice kind="error">{failure}</FormNotice>}
        {made ? <div ref={shown} className="flex flex-col gap-4">{show(made)}</div> : children(wrong)}
      </Dialog>
      {dialog}
    </>
  );
}
