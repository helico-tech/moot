import { useQuery } from "@tanstack/react-query";
import { type AriaAttributes, type KeyboardEvent, type ReactNode, type RefObject, useId, useRef, useState } from "react";
import { call } from "@/api/client";
import { type Boot, MEMBERS } from "@/api/events";
import { Completions, type Offered, rowId } from "@/components/ui/completions";
import { useFinder } from "@/lib/find";
import { used } from "@/lib/recent";
import { byShortName } from "@/lib/shortnames";
import { type Typed, typedAt, wholeNameAt } from "@/lib/typed";
import { byName, type Channel, channelIcon, useChannels } from "./channels";

const MOST = 8; // rows
const LISTS = { "@": "People", "#": "Channels", ":": "Emoji" };

/** What the box does while a name is written in it. */
export type Completing = {
  /** The text has changed, by these letters (`typing`), or only the place in it. */
  look: (typing: boolean, letters?: string | null) => void;
  close: () => void;
  /** Takes the keys that are for the list. */
  onKey: (event: KeyboardEvent) => void;
  /** Of the field. */
  aria: AriaAttributes;
  list: ReactNode;
};

/** A row, and what comes into the text in place of what was typed: a name and a space, or one emoji (`alone`). */
type Offer = Offered & { insert: string; alone?: boolean };

/** The names that can be meant, best first. None until it is known who is in the channel: the order would change under one's fingers. */
function useOffers(typed: Typed | undefined, channel: Channel, boot: Boot): Offer[] {
  const { contains, startsWith } = useFinder(), { sign, name = "" } = typed ?? {};
  // shortcut: the first 1000 people of a channel, get the next page when a team is larger than that
  const members = useQuery({ queryKey: [...MEMBERS, channel.id], queryFn: ({ signal }) => call("channel.members", { channel: channel.id, limit: 1000 }, signal), enabled: sign === "@" });
  const all = useChannels(sign === "#");
  /** Those that have it, and first those that start with it. */
  const best = <T,>(from: T[], names: (one: T) => string[]) =>
    from.filter((one) => names(one).some((text) => contains(text, name))).sort((a, b) => Number(names(b).some((text) => startsWith(text, name))) - Number(names(a).some((text) => startsWith(text, name))));

  if (sign === ":") return byShortName(name, MOST).map(({ name, emoji }) => ({ id: name, label: name, emoji, insert: emoji, alone: true }));
  if (sign === "#") {
    if (!all.loaded && !all.failed) return [];
    const open = all.channels.filter(({ kind, archived_at }) => kind !== "dm" && archived_at === null).sort(byName);
    return best(open, (one) => [one.name ?? ""]).slice(0, MOST).map((one) => ({ id: `${one.id}`, label: one.name ?? "", icon: channelIcon(one), said: `#${one.name}`, insert: `#${one.name}` }));
  }
  if (sign !== "@" || (!members.data && !members.isError)) return [];
  const inside = members.data && new Set(members.data.items.map(({ user_id }) => user_id)), isIn = (id: number) => !inside || inside.has(id);
  const others = boot.users.filter(({ id, deactivated_at }) => deactivated_at === null && id !== boot.me.user.id).sort((a, b) => a.name.localeCompare(b.name));
  const people = best(others, (one) => [one.name, one.handle]).sort((a, b) => Number(isIn(b.id)) - Number(isIn(a.id)));
  const everyone: Offer[] = channel.kind !== "dm" && startsWith("channel", name) ? [{ id: "channel", label: "@channel", icon: "users", note: `Everyone in #${channel.name}`, insert: "@channel" }] : [];
  return [
    ...people.slice(0, MOST - everyone.length).map((user) => ({ id: `${user.id}`, label: user.name, user, note: isIn(user.id) ? `@${user.handle}` : channel.kind === "dm" ? "not in this conversation" : "not in this channel", insert: `@${user.handle}` })),
    ...everyone,
  ];
}

/** Offers people after an `@`, channels after a `#`, and emoji after a `:`: ui.md, section 5.4. */
export function useCompletions(box: RefObject<HTMLTextAreaElement | null>, channel: Channel, boot: Boot): Completing {
  const [typed, setTyped] = useState<Typed>(), [at, setAt] = useState(0), id = useId();
  const offers = useOffers(typed, channel, boot), here = Math.min(at, offers.length - 1);
  /** Where the name starts that somebody wants no help with. */
  const refused = useRef<number>(undefined);

  const look = (typing: boolean, letters?: string | null) => {
    const { value, selectionStart: from, selectionEnd: to } = box.current!, whole = letters?.endsWith(":") ? wholeNameAt(value, from) : undefined;
    if (whole) {
      close();
      box.current!.setSelectionRange(whole.from, from);
      document.execCommand("insertText", false, whole.emoji); // one step back gives what was typed, and in Safari takes that too
      return used(whole.emoji);
    }
    const now = from === to ? typedAt(value, from) : undefined;
    if (now?.from !== refused.current) refused.current = undefined;
    if (refused.current !== undefined || (!typing && !typed)) return; // it opens for who writes, and not for who only comes by
    if (now?.from === typed?.from && now?.name === typed?.name) return;
    setTyped(now);
    setAt(0);
  };
  const close = () => setTyped(undefined);
  const pick = ({ id }: Offered) => {
    const field = box.current!, offer = offers.find((one) => one.id === id), end = field.selectionEnd;
    if (!typed || !offer) return;
    field.focus();
    field.setSelectionRange(typed.from, end);
    // As if it was typed: the browser's own undo takes it back.
    document.execCommand("insertText", false, offer.alone || /^\s/.test(field.value.slice(end)) ? offer.insert : `${offer.insert} `);
    if (offer.alone) used(offer.insert);
    close();
  };

  const onKey = (event: KeyboardEvent) => {
    if (offers.length === 0 || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
    if (step) setAt((here + step + offers.length) % offers.length);
    else if (event.key === "Enter" || event.key === "Tab") pick(offers[here]!);
    else if (event.key === "Escape") { refused.current = typed?.from; close(); }
    else return;
    event.preventDefault();
    event.stopPropagation(); // that Esc is for nothing else
  };

  const open = typed !== undefined && offers.length > 0;
  return {
    look, close, onKey,
    aria: open ? { "aria-autocomplete": "list", "aria-controls": id, "aria-activedescendant": rowId(id, here) } : {},
    list: open && <Completions over={box} id={id} label={LISTS[typed.sign]} items={offers} at={here} onAt={setAt} match={typed.name} onPick={pick} />,
  };
}
