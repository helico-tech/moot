import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { call, type Schema } from "@/api/client";
import { useBoot } from "@/app/boot";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { Tag } from "@/components/ui/tag";
import { AboutBots, BotsSkeleton } from "./BotsSkeleton";
import { Content } from "./Content";
import { NewToken, type Token, TokenRows, TOKENS, useRevoke } from "./Tokens";

type User = Schema<"User">;

/** `/settings/bots`, for admins: the accounts for programs, and the tokens that these sign in with. */
export function Bots() {
  const { users } = useBoot(), bots = users.filter(({ kind, deactivated_at }) => kind === "bot" && deactivated_at === null).sort((a, b) => a.name.localeCompare(b.name));
  const ids = bots.map(({ id }) => id), key = [...TOKENS, ids], qc = useQueryClient();
  // The tokens of all of them. No event tells of those: they are read again when the tab is shown, and when there is another bot.
  const { data: tokens, error, refetch } = useQuery({
    queryKey: key,
    queryFn: async ({ signal }) => (await Promise.all(ids.map((user) => call("token.list", { user }, signal)))).flatMap(({ items }) => items),
    placeholderData: keepPreviousData,
    refetchOnWindowFocus: "always",
  });
  const [bot, setBot] = useState<User | "new">("new"), [makes, setMakes] = useState(false);
  const start = useRef<HTMLButtonElement>(null), makeFor = (bot: User | "new") => () => { setBot(bot); setMakes(true); };
  const buttonOf = (id?: number) => document.getElementById(`new-token-${id}`) ?? start.current, revoked = useRef<number>(undefined);
  const revoke = useRevoke((id) => qc.setQueryData<Token[]>(key, (all) => all?.filter((one) => one.id !== id)), () => buttonOf(revoked.current));

  if (!tokens && bots.length > 0) return error ? (
    <EmptyState
      icon="warning"
      title="Can’t load the bots"
      text="Check your connection and try again."
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
    />
  ) : <BotsSkeleton />;

  const make = <Button ref={start} variant="primary" icon="plus" onClick={makeFor("new")}>New bot</Button>;
  return (
    <>
      {bots.length === 0 ? <EmptyState icon="bot" title="No bots yet" text="A bot is an account for a program. It posts with a token." action={make} /> : (
        <Content>
          <AboutBots />
          {make}
          <ul aria-label="Bots" className="mt-4 grid gap-4">
            {bots.map((bot) => {
              const { id, name, handle } = bot, its = tokens?.filter(({ user_id }) => user_id === id) ?? [];
              return (
                <Card key={id} start={<Avatar user={bot} />} title={name} tags={<Tag>Bot</Tag>} text={`@${handle}`}>
                  {its.length > 0 ? <TokenRows label={`Access tokens of ${name}`} tokens={its} of={name} onRevoke={(one) => { revoked.current = id; revoke.ask(one); }} className="px-2" />
                    : <p className="flex h-14 items-center px-4 text-muted-foreground">No tokens yet</p>}
                  <Button id={`new-token-${id}`} size="sm" icon="plus" aria-label={`New token for ${name}`} onClick={makeFor(bot)} className="mx-4 mt-2 mb-4">New token</Button>
                </Card>
              );
            })}
          </ul>
        </Content>
      )}
      <NewToken bot={bot} open={makes} setOpen={setMakes} back={() => buttonOf(bot === "new" ? undefined : bot.id)} />
      {revoke.dialog}
    </>
  );
}
