import { useLayoutEffect, useRef, useState } from "react";
import type { Message } from "@/api/messages";
import { Avatar, type Face } from "@/components/ui/avatar";
import { ListRow } from "@/components/ui/list-row";
import { AddReaction, Reaction } from "@/components/ui/reaction";
import { Sheet } from "@/components/ui/sheet";
import { Tag } from "@/components/ui/tag";
import { Tooltip } from "@/components/ui/tooltip";
import { useHold } from "@/lib/hold";
import { EmojiPicker } from "./EmojiPicker";

const NAMED = 10; // people in a tooltip

export type React = (message: Message, emoji: string, on: boolean) => void;

/** Who reacts, and what one can do about it. */
export type Reacting = {
  me: number;
  /** Everybody, by id. */
  people: Map<number, Face>;
  onReact: React;
  /** Opens who one of them is. */
  onPerson?: (user: number) => void;
};

type Of = Message["reactions"][number];
const list = new Intl.ListFormat("en-GB", { type: "conjunction" });

/** "Daan Visser, Priya Nair and you". You come last. */
export function who({ user_ids }: Of, { me, people }: Pick<Reacting, "me" | "people">) {
  const others = user_ids.filter((id) => id !== me).map((id) => people.get(id)?.name ?? "Somebody"), more = others.length - NAMED;
  const names = more > 1 ? [...others.slice(0, NAMED), `${more} others`] : others; // one more takes no more room than "1 other"
  return list.format(user_ids.includes(me) ? [...names, "you"] : names);
}

type Props = Reacting & { message: Message; /** "Daan Visser’s" */ whose: string; /** Whether one can add another. */ adds: boolean };

/** Below the text of a message: ui.md, section 6, "Reactions". */
export function Reactions({ message, whose, adds, ...by }: Props) {
  const [picking, setPicking] = useState(false), [listed, setListed] = useState<{ emoji: string; open: boolean }>(), { onReact, onPerson } = by;
  const held = message.reactions.find(({ emoji }) => emoji === listed?.emoji);
  if (listed?.open && !held) setListed({ ...listed, open: false }); // or it would open by itself when somebody adds that one again
  return (
    <div data-slot="message-reactions" role="group" aria-label="Reactions" className="mt-1 flex flex-wrap gap-1 max-sm:mt-2 max-sm:mb-2 max-sm:gap-y-3">
      {message.reactions.map((one) => <Chip key={one.emoji} one={one} by={by} onPress={(on) => onReact(message, one.emoji, on)} onHold={() => setListed({ emoji: one.emoji, open: true })} />)}
      {adds && (
        <EmojiPicker open={picking} setOpen={setPicking} align="start" onPick={(emoji) => onReact(message, emoji, true)} trigger={<AddReaction label={`Add a reaction to ${whose} message`} />} />
      )}
      {listed && (
        <Sheet label="Reactions" open={listed.open} onOpenChange={(open) => setListed({ ...listed, open })} className="px-2">
          <p className="px-2 pb-2 text-title">{listed.emoji} {held?.user_ids.length}</p>
          <ul>
            {held?.user_ids.map((id) => {
              const user = by.people.get(id), open = user && onPerson && (() => { setListed({ ...listed, open: false }); onPerson(id); });
              return <ListRow key={id} start={user && <Avatar user={user} />} title={user?.name ?? "Somebody"} tags={id === by.me ? <span className="self-baseline text-xs text-faint">You</span> : user?.kind === "bot" && <Tag>Bot</Tag>} onClick={open} />;
            })}
          </ul>
        </Sheet>
      )}
    </div>
  );
}

function Chip({ one, by, onPress, onHold }: { one: Of; by: Reacting; onPress: (on: boolean) => void; onHold: () => void }) {
  const mine = one.user_ids.includes(by.me), hold = useHold(onHold), button = useRef<HTMLButtonElement>(null);
  // It goes with the last one who takes theirs off, and would take the focus along: the next one has it then, or the message.
  useLayoutEffect(() => {
    const chip = button.current!;
    return () => {
      if (chip !== document.activeElement) return;
      const next = chip.nextElementSibling, message = chip.closest("article");
      queueMicrotask(() => { if (!chip.isConnected) (next?.matches("[aria-pressed]") && next.isConnected ? next as HTMLElement : message)?.focus({ preventScroll: true }); }); // React hears of no focus before it is done
    };
  }, []);
  const names = who(one, by);
  return (
    <Tooltip text={`${names === "you" ? "You" : names} reacted with ${one.emoji}`}>
      <Reaction ref={button} emoji={one.emoji} count={one.user_ids.length} mine={mine} onMouseDown={(event) => event.preventDefault() /* who writes goes on writing */} onClick={() => onPress(!mine)} {...hold} />
    </Tooltip>
  );
}
