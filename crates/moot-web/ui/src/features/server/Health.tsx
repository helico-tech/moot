import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { ApiError, call, type Output } from "@/api/client";
import { said, sorry } from "@/api/failed";
import { Page } from "@/app/Page";
import { useMine, wayBack } from "@/app/ServerShell";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { CopyField } from "@/components/ui/copy-field";
import { EmptyState } from "@/components/ui/empty-state";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input, SearchInput } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { toast } from "@/components/ui/toast";
import { Content } from "@/features/settings/Content";
import { copy } from "@/lib/copy";
import { shortMoment, size } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { HEALTH, WORKSPACES } from "./pages";

type Check = Output<"server.check">;
const CHECK = ["server.check"] as const;
const MINUTE = 60_000;

/** Copy only what the server prepared, not the page, the problems or anything typed here. */
function Report({ report }: { report: string }) {
  const [byHand, setByHand] = useState(false);
  const take = async () => {
    if (await copy(report)) toast("Copied.");
    else setByHand(true);
  };
  return byHand ? <CopyField block named label="Copy for a bug report" value={report} /> : <Button icon="copy" onClick={take}>Copy for a bug report</Button>;
}

function Numbers({ check }: { check: Check }) {
  const { wrong, version, started_at, connected, disk, workspaces, pushes, webhooks, provider, settings } = check;
  return (
    <>
      <div className="grid gap-2">
        {wrong.length ? wrong.map(({ what, message }) => <FormNotice key={what} kind="warn">{message}</FormNotice>) : <p role="status" className="font-semibold">All is well.</p>}
      </div>
      <div className="mt-4 flex flex-wrap items-center justify-between gap-4">
        <p>moot {version} · {connected} connected<span className="block text-xs text-muted-foreground">Started {shortMoment(started_at)}</span></p>
        <Report report={check.report} />
      </div>
      <ul className="-mx-2 mt-4" aria-label="Server numbers">
        <ListRow whole title={disk.free === null ? "Free disk space unknown" : `${size(disk.free)} free on disk`}
          text={`Server database ${size(disk.server)} · Log ${size(disk.log)} · Backups ${size(disk.backups)}`}
          detail={<>Copies before upgrades {size(disk.copies)} · Before 0.4.0 {size(disk.before)}
            {(disk.copies + disk.before + disk.backups > 0) && <span className="block">Old copies you no longer need can be removed.</span>}</>} />
        {workspaces.map(({ id, database, wal, files, slowest_op, slowest_ms, longest_wait_ms }) => (
          <ListRow key={id} whole title={`Workspace ${id} · ${size(database + wal + files)}`}
            text={`Database ${size(database)} · Write-ahead log ${size(wal)} · Files ${size(files)}`}
            detail={slowest_op ? `Last hour: ${slowest_op} was slowest at ${slowest_ms} ms · Longest wait for the database ${longest_wait_ms} ms` : "No requests in the last hour"} />
        ))}
        {pushes.map(({ service, browsers, sent, failed, last_sent_at, skipped }) => (
          <ListRow key={service} whole title={`Pushes · ${service}`} text={`${browsers} ${browsers === 1 ? "browser" : "browsers"} · ${sent} sent · ${failed} failed`}
            detail={<>{last_sent_at !== null && `Last sent ${shortMoment(last_sent_at)}`}{skipped.length > 0 && <span className="block">Skipped: {skipped.map(({ reason, count }) => `${reason} (${count})`).join(", ")}</span>}</>} />
        ))}
        {webhooks.map(({ workspace_id, id, sent, failed, waiting }) => (
          <ListRow key={`${workspace_id}/${id}`} whole title={`Webhook ${id} · Workspace ${workspace_id}`} text={`${sent} sent · ${failed} failed · ${waiting} waiting`} />
        ))}
        {provider && <ListRow whole title="Sign-ins with the login provider" text={`${provider.begun} begun · ${provider.returned} came back · ${provider.done} signed in · ${provider.failed} failed`}
          detail={provider.last_done_at === null ? "No sign-ins yet" : `Last sign-in ${shortMoment(provider.last_done_at)}`} />}
        <ListRow whole title="Settings" text={settings.file ?? "No settings file"}
          detail={settings.settings.map(({ name, source }) => `${name} (${source})`).join(" · ") || "All defaults"} />
      </ul>
    </>
  );
}

function Problems() {
  const [typed, setTyped] = useState(""), [request, setRequest] = useState(""), [invalid, setInvalid] = useState(false);
  const { data, error, refetch, hasNextPage, fetchNextPage, isFetchingNextPage, isFetchNextPageError } = useInfiniteQuery({
    queryKey: ["server.list_problems", request],
    queryFn: ({ pageParam, signal }) => call("server.list_problems", { request: request || null, cursor: pageParam, limit: 5 }, signal),
    initialPageParam: null as string | null,
    getNextPageParam: ({ next_cursor }) => next_cursor,
    refetchOnWindowFocus: "always", refetchInterval: MINUTE, gcTime: 0,
  });
  const items = data?.pages.flatMap((page) => page.items);
  const find = () => {
    const number = typed.trim().toLowerCase(), bad = !!number && !/^[0-9a-hjkmnp-tv-z]{8}$/.test(number);
    setInvalid(bad);
    if (!bad) {
      if (number === request) void refetch();
      else setRequest(number);
    }
    return false;
  };
  return (
    <section className="mt-8 border-t pt-6">
      <h2 className="font-semibold">Last problems</h2>
      <p className="mt-1 text-muted-foreground">Warnings and errors since moot started. Look up the number shown under an error.</p>
      <Form className="my-4 flex max-w-100 gap-2" onSubmit={find}>
        <Field className="flex-1" error={invalid && "Enter the 8 letters and digits of the request number."}>
          <SearchInput aria-label="Request number" placeholder="Request number" autoCapitalize="none" spellCheck={false} value={typed} onValueChange={(value) => { setTyped(value); if (!value) setRequest(""); }} />
        </Field>
        <Button type="submit">Filter</Button>
      </Form>
      {items && items.length > 0 && (!error || isFetchNextPageError) && (
        <ul aria-label="Problems" className="-mx-2">{items.map(({ event, level, first_at, last_at, count, line, requests }, index) => (
          <ListRow key={index} whole title={`${level === "warn" ? "Warning" : level === "error" ? "Error" : level} · ${event}`}
            text={count === 1 ? shortMoment(last_at) : `${count} times · First ${shortMoment(first_at)} · Last ${shortMoment(last_at)}`}
            detail={<>{line}{requests.length > 0 && <span className="block">Request numbers: {requests.join(", ")}</span>}</>} />
        ))}</ul>
      )}
      {error ? <EmptyState inline icon="warning" title="Can’t load these problems" text={said(error)} action={<Button onClick={() => void (isFetchNextPageError ? fetchNextPage() : refetch())}>Try again</Button>} />
        : !items ? <ListSkeleton rows={1} className="-mx-2" />
          : !items.length ? <p role="status" className="min-h-14 text-muted-foreground">{request ? "No problem with this number." : "No problems yet."}</p>
            : hasNextPage && <Button className="mt-4" loading={isFetchingNextPage} onClick={() => void fetchNextPage()}>Show older problems</Button>}
    </section>
  );
}

function LogMore({ current }: { current: Check["log"] }) {
  const qc = useQueryClient(), [log, setLog] = useState(""), [slow, setSlow] = useState(""), [duration, setDuration] = useState("");
  const [sending, setSending] = useState<"more" | "end">(), [wrong, setWrong] = useState<{ field: string; message: string }>(), [failure, setFailure] = useState<ReactNode>();
  const error = (field: string) => wrong?.field === field && wrong.message;
  const change = async (how: "more" | "end") => {
    setFailure(undefined);
    setWrong(undefined);
    // Only the explicit end button may send an empty request.
    if (how === "more" && !log.trim() && !slow.trim()) {
      setWrong({ field: "log", message: "Enter a level or a time for slow requests." });
      return false;
    }
    setSending(how);
    try {
      const levels = await call("server.set_log", how === "end" ? {} : { log: log.trim() || undefined, slow: slow.trim() || undefined, for: duration.trim() || undefined });
      // The report itself includes the levels, so changing only the fields would leave the copy out of date.
      await qc.invalidateQueries({ queryKey: CHECK });
      toast(levels.expires_at === null ? "Back to the log settings." : `Logging more until ${shortMoment(levels.expires_at)}.`);
    } catch (error) {
      if (how === "end") sorry(error);
      else if (error instanceof ApiError && error.field && ["log", "slow", "for"].includes(error.field)) setWrong({ field: error.field, message: error.message });
      else setFailure(said(error));
    }
    setSending(undefined);
    return false;
  };
  return (
    <section className="mt-8 border-t pt-6">
      <h2 className="font-semibold">Log more for a while</h2>
      <p className="mt-2 wrap-anywhere">Now: <Code>{current.log}</Code> · Slow requests: <Code>{current.slow}</Code></p>
      {current.expires_at !== null && <div className="mt-2 flex flex-wrap items-center gap-2">
        <p>Changed by account {current.by_id} until {shortMoment(current.expires_at)}.</p>
        <Button loading={sending === "end"} disabled={!!sending} onClick={() => void change("end")}>End now</Button>
      </div>}
      <p className="mt-4 text-pretty text-muted-foreground">With http=debug the log says what is asked and when, and not by whom. No level shows what people write.</p>
      <p className="mt-2 text-pretty text-muted-foreground">You can only add to what the settings log. A restart ends the change.</p>
      <Form className="mt-4 flex max-w-100 flex-col gap-4" onSubmit={() => change("more")}>
        {failure && <FormNotice kind="error">{failure}</FormNotice>}
        <Field label="Log level" hint="For all parts: error, warn, info or debug. For some: http=debug,push=debug." error={error("log")}>
          <Input autoCapitalize="none" spellCheck={false} value={log} onValueChange={setLog} />
        </Field>
        <Field label="Count a request as slow after" hint="A time such as 200ms or 2s." error={error("slow")}>
          <Input autoCapitalize="none" spellCheck={false} value={slow} onValueChange={setSlow} />
        </Field>
        <Field label="How long" hint="Minutes or hours, as in 30m or 2h. At most 24h." error={error("for")}>
          <Input autoCapitalize="none" spellCheck={false} placeholder="15m" value={duration} onValueChange={setDuration} />
        </Field>
        <Button type="submit" variant="primary" className="self-start" loading={sending === "more"} disabled={!!sending}>Log more</Button>
      </Form>
    </section>
  );
}

/** `/server/health`: the server has no stream. Check again when a temporary change ends, and at least once a minute while the page is open. */
export default function Health() {
  const mine = useMine(), phone = usePhone();
  const { data, error, refetch } = useQuery({
    queryKey: CHECK, queryFn: ({ signal }) => call("server.check", {}, signal), gcTime: 0, refetchOnWindowFocus: "always",
    refetchInterval: ({ state }) => {
      const left = (state.data?.log.expires_at ?? 0) - Date.now();
      return left > 0 ? Math.min(MINUTE, left) : MINUTE;
    },
  });
  return (
    <Page title={HEALTH.name} back={phone ? { label: "Back to workspaces", to: WORKSPACES.to } : wayBack(mine)}>
      <Content>
        {error ? <EmptyState inline icon="warning" title="Can’t check the server" text={said(error)} action={<Button onClick={() => void refetch()}>Try again</Button>} />
          : data ? <div className="text-sm"><Numbers check={data} /><Problems /><LogMore current={data.log} /></div>
            : <ListSkeleton className="-mx-2" />}
      </Content>
    </Page>
  );
}
