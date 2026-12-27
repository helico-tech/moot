import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Navigate } from "react-router";
import { ApiError, call, type Output } from "@/api/client";
import { makePasskey, showPasskey } from "@/api/passkey";
import { lastOf, type Mine, useAccount } from "@/app/account";
import type { Way } from "@/app/boot";
import { turnOn, WHY } from "@/app/push";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { TextLink } from "@/components/ui/text-link";
import { ACCOUNT, INVITES, TOKENS, WEBHOOKS } from "@/features/settings/pages";
import { ago, date } from "@/lib/format";
import { belongTo, inUse } from "@/lib/kept";
import { Card, CardSkeleton, Submit } from "./Card";
import { usePress } from "./press";
import { leaveFor, useCameBack } from "./provider";
import { useToken } from "./token";

type Shown = Output<"allow.show">;
type Done = Output<"allow.answer">;

const PAGE = "/account/allow";
const HOW: Record<string, string> = { cli: "from the command line", mcp: "over MCP", http: "over HTTP", web: "in a browser" };
/** The secret that the answer has, for the program alone: what it is, and what to do when the program did not get it. */
const GIVES: Record<string, { what: string; undo: string; at?: string } | undefined> = {
  "token.create": { what: "token", undo: "revoke it", at: TOKENS.to },
  "invite.create": { what: "invite link", undo: "revoke it", at: INVITES.to },
  "webhook.create": { what: "webhook address", undo: "delete it", at: WEBHOOKS.to },
  "account.sign_in_link": { what: "sign-in link", undo: "make a new one, and this one stops working" },
};

/** `/account/allow#<secret>`: what a program asked for, and a person says yes or no to (ui.md, 5.16). */
export function Allow() {
  const secret = useToken(PAGE);
  return secret ? <Question key={secret} secret={secret} /> : <Over />;
}

const Over = () => <Card title="This question is over." text="Ask again from where you came." />;

function Question({ secret }: { secret: string }) {
  const { data, error, isFetching, refetch } = useQuery({ queryKey: ["allow.show", secret], queryFn: ({ signal }) => call("allow.show", { secret }, signal), staleTime: Infinity, gcTime: 0 });
  const { data: mine } = useAccount(data !== undefined), [done, setDone] = useState<Done>();
  const again = async () => { await refetch(); };

  if (error instanceof ApiError && error.status === 401) return <Navigate to="/login" replace state={{ from: PAGE, why: inUse() ? "signed out" : "nobody" } satisfies Way} />;
  if (error instanceof ApiError && error.code === "gone" && !done) return <Over />;
  if (!data) return !error ? <CardSkeleton /> : (
    <Card title="Can’t load this question" text="moot didn’t answer. Check your connection and try again."><Button size="lg" className="w-full" loading={isFetching} onClick={() => void again()}>Try again</Button></Card>
  );
  const { outcome, message } = done ?? data;
  if (outcome === "done") return <Said title="Done.">{data.asked_with && GIVES[data.operation] && <Gets shown={data} by={data.asked_with} />}</Said>;
  if (outcome === "refused") return <Said title="That didn’t work." why={message} />;
  if (outcome === "no") return <Said title="Nothing happened." />;
  if (data.needs_passkey) return <PasskeyFirst made={again} />;
  return <Asked shown={data} mine={mine} secret={secret} goes={outcome === "go"} said={setDone} again={again} />;
}

/** The end of it. What was pressed is gone, so the page has the focus and is read. */
function Said({ title, why, children }: { title: string; why?: string | null; children?: ReactNode }) {
  useEffect(() => { document.querySelector("main")?.focus(); }, []);
  return <Card title={title} text={`${why ? `${why} ` : ""}You can close this page.`}>{children && <p className="text-sm text-pretty wrap-anywhere">{children}</p>}</Card>;
}

/** What somebody called their token never fills the line: it can be as long as a sentence of ours. */
const short = (name: string) => { const all = [...name]; return all.length > 40 ? `${all.slice(0, 39).join("")}…` : name; };
const Name = ({ children }: { children: string }) => <strong className="font-semibold text-foreground">{short(children)}</strong>;

function Gets({ shown: { operation, workspace_address }, by }: { shown: Shown; by: NonNullable<Shown["asked_with"]> }) {
  const { what, undo, at } = GIVES[operation]!;
  return <><Name>{by.name}</Name> gets the new {what} now. If it does not, {at ? <TextLink href={`/${workspace_address}${at}`}>{undo}</TextLink> : undo}.</>;
}

function PasskeyFirst({ made }: { made: () => Promise<void> }) {
  const { press, busy, waits, notice, restart } = usePress();
  const make = () => press(async (asking) => {
    await call("passkey.finish", await asking(makePasskey(await call("passkey.start", {}))));
    await made();
    restart(); // still here: the question did not come
  });
  return (
    <Card title="Make a passkey first" text="You have nothing yet to show that it is you.">
      <Form onSubmit={make} className="flex flex-col gap-4">
        {notice}
        <Submit busy={busy} disabled={waits}>Make a passkey</Submit>
      </Form>
    </Card>
  );
}

type AskedProps = { shown: Shown; mine: Mine | undefined; secret: string; /** Somebody said yes already, and now this page does it. */ goes: boolean; said: (done: Done) => void; /** Asks the server once more what it is about. */ again: () => Promise<void> };

function Asked({ shown, mine, secret, goes, said, again }: AskedProps) {
  const { workspace_name, lines, asked_with: by, asked_how, asked_from, asked_at, operation, action } = shown, gives = GIVES[operation];
  const home = mine && (lastOf(mine) ?? mine.workspaces[0])?.address, account = "look where you are signed in";
  return (
    <Card title={`${by ? short(by.name) : "A browser where you are signed in"} asks: ${action}`}>
      <div className="flex flex-col gap-4 text-sm">
        {(workspace_name || lines.length > 0) && (
          <div className="flex flex-col gap-1 rounded-lg border bg-card px-4 py-3 wrap-anywhere">
            {workspace_name && <p className="text-muted-foreground">In {workspace_name}</p>}
            {lines.map((line, at) => <p key={at}>{line}</p>)}
          </div>
        )}
        <div className="flex flex-col gap-1 text-pretty wrap-anywhere text-muted-foreground">
          <p>Asked {ago(asked_at)} {HOW[asked_how]}, from {asked_from}.</p>
          {by && <p><Name>{by.name}</Name> is an access token of yours, made on {date(by.created_at)}.</p>}
          <p>Did you not ask for this? Then say no, and {by ? <TextLink href={`/${by.workspace_address}${TOKENS.to}`}>revoke it</TextLink> : home ? <TextLink href={`/${home}${ACCOUNT.to}`}>{account}</TextLink> : account}.</p>
        </div>
        {gives && asked_how === "mcp" && <FormNotice>The agent will see the new {gives.what}, and it stays in its conversation.</FormNotice>}
        {goes ? <Goes shown={shown} mine={mine} secret={secret} said={said} again={again} /> : <YesOrNo shown={shown} secret={secret} said={said} again={again} />}
      </div>
    </Card>
  );
}

/** On a phone each has half of the width. */
const Buttons = ({ children }: { children: ReactNode }) => <div className="flex gap-2 pt-2 max-sm:*:flex-1 sm:justify-end">{children}</div>;

type DoesProps = Omit<AskedProps, "goes" | "mine">;

function YesOrNo({ shown: { prove, start }, secret, said, again }: DoesProps) {
  const { press, busy, waits, notice, say } = usePress(), { provider = "" } = useServer(), no = useRef<HTMLButtonElement>(null), [yes, setYes] = useState(false);
  useCameBack(say);
  // Enter says no.
  useEffect(() => { no.current?.focus(); }, []);

  /** What went wrong can have used up the challenge, or it is not the same question any more: so it is read again. */
  const answer = async (input: Partial<Awaited<ReturnType<typeof showPasskey>>> & { allow: boolean }) => {
    try {
      said(await call("allow.answer", { secret, ...input }));
    } catch (error) {
      await again();
      throw error;
    }
  };
  const refuse = () => { setYes(false); void press(() => answer({ allow: false })); };
  const allow = () => {
    setYes(true);
    if (prove === "provider") void press(async () => leaveFor(await call("provider.again", { to: PAGE, secret })), undefined, "provider");
    else void press(async (asking) => answer({ allow: true, ...(start && await asking(showPasskey(start))) }));
  };
  return (
    <>
      {notice}
      <Buttons>
        <Button ref={no} size="lg" loading={busy !== undefined && !yes} disabled={waits || (busy !== undefined && yes)} onClick={refuse}>No</Button>
        <Button variant="primary" size="lg" wraps={prove === "provider"} loading={busy !== undefined && yes} disabled={waits || (busy !== undefined && !yes)} onClick={allow}>
          {prove === "provider" ? `Sign in with ${provider}` : busy === "browser" ? "Look at your browser…" : "Allow"}
        </Button>
      </Buttons>
    </>
  );
}

/** For what only a browser can do: the button that does it. The step takes the secret along, so who asked gets the answer. */
function Goes({ shown: { operation, workspace_address }, mine, secret, said, again }: DoesProps & { mine: Mine | undefined }) {
  const { press, busy, waits, notice, say, restart } = usePress(), [why, setWhy] = useState<"blocked" | "install" | "none">(), button = useRef<HTMLButtonElement>(null);
  useCameBack(say);
  useEffect(() => { button.current?.focus(); }, []); // the one that was pressed is gone

  const place = mine?.workspaces.find(({ address }) => address === workspace_address);
  const label = operation === "passkey.create" ? "Make a passkey" : operation === "provider.connect" ? "Connect" : "Show notifications on this device";
  const work = async (asking: <T>(answer: Promise<T>) => Promise<T>) => {
    if (operation === "provider.connect") return leaveFor(await call("provider.start", { to: PAGE, secret }));
    if (operation === "passkey.create") await call("passkey.finish", { ...(await asking(makePasskey(await call("passkey.start", {})))), secret });
    else {
      belongTo(mine!.account.id, { id: place!.id, address: place!.address }); // what is on here is kept for that workspace
      const now = await turnOn(`/${place!.address}`, secret);
      if (now === "off") return restart(); // they closed the question of the browser
      if (now !== "on") return setWhy(now);
    }
    said({ outcome: "done", message: null });
  };
  const go = () => press(async (asking) => {
    try {
      await work(asking);
    } catch (error) {
      await again();
      throw error;
    }
  });
  return (
    <>
      {notice}
      {why ? <FormNotice kind={why === "blocked" ? "warn" : "info"}>{WHY[why]}</FormNotice> : (
        <Buttons><Button ref={button} variant="primary" size="lg" loading={busy !== undefined} disabled={waits || (operation === "push.subscribe" && !place)} onClick={() => void go()}>{busy === "browser" ? "Look at your browser…" : label}</Button></Buttons>
      )}
    </>
  );
}
