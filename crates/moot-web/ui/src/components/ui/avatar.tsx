import { useState } from "react";
import { base } from "@/lib/address";
import { cn } from "@/lib/utils";

/** What the server says of a person or a bot, as far as a face needs it. */
export type Face = { id: number; name: string; kind?: "human" | "bot"; avatar_url?: string | null };

/** White is 5:1 or more on each. None is the accent or the red of delete, so a face never looks like a button. */
const COLOURS = ["bg-[#6E56B5]", "bg-[#2F7A5B]", "bg-[#4A5FA5]", "bg-[#A8563A]", "bg-[#8A6420]", "bg-[#2A7480]", "bg-[#5A6B7F]", "bg-[#9A4673]"];

/** `--dot`: how far in from the right and the bottom the middle of the presence dot is, so that it sits on the edge of the circle. */
const SIZES = {
  20: "size-5 text-[11px] [--dot:2px]",
  28: "size-7 text-[11px] [--dot:4px]",
  36: "size-9 text-[13px] [--dot:5px]",
  48: "size-12 text-[16px] [--dot:7px]",
  72: "size-18 text-[24px] [--dot:11px]",
};

const letters = new Intl.Segmenter();
const first = (word: string) => [...letters.segment(word)][0]?.segment.toUpperCase() ?? "";

/** Of the first name and the last one, which starts with a capital: "Noor de Vries" is NV, "Aiko Tanaka 田中愛子" is AT. Of one word its first two letters. */
export function initials(name: string) {
  const [one = "", ...more] = name.split(/\s+/).filter(Boolean);
  const last = more.findLast((word) => /^\p{Lu}/u.test(word)) ?? more.at(-1);
  return first(one) + (last ? first(last) : first(one.slice(first(one).length)));
}

type Props = {
  user: Face;
  size?: keyof typeof SIZES;
  /** People only. No page open is `away` too. */
  presence?: "active" | "away";
  className?: string;
};

/** A picture, or the initials: round for a person, a rounded square for a bot. Decoration: what it stands in says the name, and the presence. */
export function Avatar({ user, size = 36, presence, className }: Props) {
  const [broken, setBroken] = useState<string | null>(null); // the address and not a yes or no: a new picture is tried again
  const picture = user.avatar_url === broken ? null : user.avatar_url;
  const word = initials(user.name);
  return (
    <span data-slot="avatar" aria-hidden="true" className={cn("relative block shrink-0 select-none", SIZES[size], className)}>
      <span
        className={cn(
          "grid size-full place-items-center overflow-hidden leading-none font-semibold text-primary-foreground forced-colors:border",
          user.kind === "bot" ? "rounded-[22%]" : "rounded-full",
          picture ? "bg-accent" : COLOURS[user.id % COLOURS.length],
          size === 20 && presence && !picture && "pr-0.5 pb-0.5", // the letter makes room for the dot
          // A gap of 2 px around the dot. Cut out and not painted, so that it is right on every ground.
          presence && "mask-[radial-gradient(circle_at_calc(100%-var(--dot))_calc(100%-var(--dot)),transparent_6px,black_6.5px)]",
        )}
      >
        {picture ? <img src={picture.startsWith("/") ? base() + picture : picture} alt="" draggable={false} onError={() => setBroken(picture)} className="size-full object-cover" />
          : size === 20 ? first(word) : word}
      </span>
      {presence && <PresenceDot presence={presence} className="absolute right-[calc(var(--dot)-4px)] bottom-[calc(var(--dot)-4px)]" />}
    </span>
  );
}

/** Filled when they are there, a ring when they are not. Drawn by its border alone: that is still there with the system's own colours. */
export const PresenceDot = ({ presence, className }: { presence: "active" | "away"; className?: string }) => (
  <span className={cn("block size-2 shrink-0 rounded-full", presence === "active" ? "border-4 border-ok" : "border-2 border-control", className)} />
);

/** Up to three faces, side by side. */
export function AvatarGroup({ users, className }: { users: Face[]; className?: string }) {
  return (
    <span data-slot="avatar-group" className={cn("flex gap-1", className)}>
      {users.slice(0, 3).map((user) => <Avatar key={user.id} user={user} size={20} />)}
    </span>
  );
}
