import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, useEffect, useRef, useState } from "react";
import { ApiError, call, type Output, type Schema, words } from "@/api/client";
import { ACCOUNT, type Mine } from "@/app/account";
import { useBoot } from "@/app/boot";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { CopyField } from "@/components/ui/copy-field";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { toast } from "@/components/ui/toast";
import { usePasskeyAgain } from "@/features/auth/Again";
import { Ask } from "@/features/channels/Ask";
import { base } from "@/lib/address";
import { openedFrom } from "@/lib/focus";
import { lastUsed } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { useStill } from "@/lib/still";
import { Content } from "./Content";
import { AboutTokens, TokensSkeleton } from "./TokensSkeleton";

type Token = Schema<"Token">;

const TOKENS = ["token.list"] as const;

/** `/settings/tokens`: what lets a program act as whoever is here, in this workspace. */
export function Tokens() {
  const qc = useQueryClient(), phone = usePhone();
  // No event tells of them: they are read again when the tab is shown.
  const { data, error, refetch } = useQuery({ queryKey: TOKENS, queryFn: ({ signal }) => call("token.list", {}, signal), refetchOnWindowFocus: "always" });
  const [makes, setMakes] = useState(false), [one, setOne] = useState<Token>(), [asks, setAsks] = useState(false);
  // An item of a menu is gone by then, and the button of the menu had the focus before. A row that has gone took its button along.
  const start = useRef<HTMLButtonElement>(null), opener = useRef<Element>(null), back = () => openedFrom(opener.current) ?? start.current;

  if (!data) return error ? (
    <EmptyState
      icon="warning"
      title="Can’t load the access tokens"
      text="Check your connection and try again."
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
    />
  ) : <TokensSkeleton />;

  const make = <Button ref={start} variant="primary" icon="plus" onClick={() => setMakes(true)}>New token</Button>;
  const revoke = async ({ id }: Token) => {
    await call("token.revoke", { token_id: id });
    qc.setQueryData<Output<"token.list">>(TOKENS, (list) => list && { ...list, items: list.items.filter((one) => one.id !== id) });
  };
  return (
    <>
      {data.items.length === 0 ? <EmptyState icon="key" title="No tokens yet" text="A token lets the CLI, a script or an agent act as you." action={make} /> : (
        <Content>
          <AboutTokens />
          {make}
          <ul aria-label="Access tokens" className="-mx-2 mt-4">
            {data.items.map((one) => {
              const text = one.last_used_at === null ? "Not used yet" : lastUsed(one.last_used_at), named = `${one.name}, ${text}`; // two can have the same name
              const ask = ({ currentTarget }: MouseEvent) => { opener.current = phone ? document.getElementById(`token-${one.id}`) : currentTarget; setOne(one); setAsks(true); };
              return (
                <ListRow
                  key={one.id}
                  title={one.name}
                  text={text}
                  actions={phone ? (
                    <Menu align="end" trigger={<IconButton id={`token-${one.id}`} icon="more" label={`More about ${named}`} />}>
                      <MenuTitle title={one.name} text={text} />
                      <MenuItem icon="trash" danger onClick={ask}>Revoke</MenuItem>
                    </Menu>
                  ) : <Button size="sm" aria-label={`Revoke ${named}`} onClick={ask}>Revoke</Button>}
                />
              );
            })}
          </ul>
        </Content>
      )}
      <NewToken open={makes} setOpen={setMakes} back={() => start.current} />
      {one && <Ask title={`Revoke “${one.name}”?`} text="Anything using it stops working at once." verb="Revoke" open={asks} onClose={() => setAsks(false)} onYes={() => revoke(one)} back={back} />}
    </>
  );
}

type Props = { open: boolean; setOpen: (open: boolean) => void; back: () => Element | null };

/** With an address in it, it is as long as the line, or longer. */
const Command = ({ children }: { children: string }) => <span className="my-1 inline-block max-w-full"><Code>{children}</Code></span>;

/** Asks for a name, and shows the new token once. When a passkey is asked for in between, that takes its place. */
function NewToken({ open, setOpen, back }: Props) {
  const { workspace } = useBoot(), qc = useQueryClient(), account = qc.getQueryData<Mine>(ACCOUNT)!.account.id, { fresh, dialog } = usePasskeyAgain(account, back);
  const [name, setName] = useState(""), [wrong, setWrong] = useState<string>(), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);
  const [secret, setSecret] = useState<string>(), [seen, setSeen] = useState(false), [was, setWas] = useState(open), waits = useStill(open), address = `${location.origin}${base()}`;
  // It starts anew each time that somebody opens it: not when it comes back with the token in it.
  if (was !== open) {
    setWas(open);
    if (open && (!secret || seen)) { setSecret(undefined); setSeen(false); setName(""); setWrong(undefined); setFailure(undefined); setSending(false); }
  }
  // The button that made it is gone.
  const shown = useRef<HTMLDivElement>(null);
  useEffect(() => { if (secret && open) shown.current?.querySelector("button")?.focus(); }, [secret, open]);

  const close = () => setOpen(false);
  const create = async () => {
    setFailure(undefined);
    setWrong(name.trim() ? undefined : "Enter a name.");
    if (!name.trim()) return false;
    const still = waits();
    setSending(true);
    try {
      const made = await fresh(async () => {
        const made = await call("token.create", { name });
        void qc.invalidateQueries({ queryKey: TOKENS }); // also when nobody waits for it any more: then it can be revoked
        return made;
      }, still, close);
      if (made) { setSecret(made.secret); setOpen(true); }
    } catch (error) {
      if (!still()) toast(words(error), { kind: "error" });
      else if (error instanceof ApiError && error.field === "name") setWrong(error.message);
      else setFailure(words(error));
    }
    if (still()) setSending(false);
    return false; // it can be sent again
  };

  return (
    <>
      <Dialog
        title="New access token"
        text={secret ? undefined : `For ${workspace.name} only.`}
        open={open}
        onOpenChange={() => { close(); setSeen(true); }}
        onSubmit={create}
        once={secret !== undefined}
        back={back}
        buttons={secret ? <DialogClose>Done</DialogClose> : <><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create</Button></>}
      >
        {failure && <FormNotice kind="error">{failure}</FormNotice>}
        {secret ? (
          <div ref={shown} className="flex flex-col gap-4">
            <CopyField label="Access token" value={secret} />
            <p>Copy it now. You won’t see it again.</p>
            <p className="border-t pt-4">On the command line, run this and paste the token: <Command>{`moot login ${address}`}</Command></p>
            <p>For an agent, the MCP address: <Command>{`${address}/mcp`}</Command></p>
          </div>
        ) : (
          <Field label="Name" hint="What it is for: a computer, a script or an agent." error={wrong}><Input autoComplete="off" value={name} onValueChange={setName} /></Field>
        )}
      </Dialog>
      {dialog}
    </>
  );
}
