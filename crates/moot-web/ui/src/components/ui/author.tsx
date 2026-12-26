import { type MouseEvent, use } from "react";
import { Reach } from "@/lib/focus";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { Avatar, type Face } from "./avatar";

type Props = {
  user: Face;
  /** Without it nobody can press it. */
  onOpen?: (event: MouseEvent) => void;
  className?: string;
};

/** The face beside a message. On a phone it is the button for who that is; a mouse can press it too, and there the name is the button. */
export function AuthorFace({ user, onOpen, className }: Props) {
  const phone = usePhone(), reach = use(Reach), face = <Avatar user={user} />;
  if (!onOpen) return <span className={cn("flex shrink-0 self-start", className)}>{face}</span>;
  if (!phone) return <span aria-hidden="true" onClick={onOpen} className={cn("flex shrink-0 cursor-pointer self-start", className)}>{face}</span>;
  // 44 px take the press, in the place of 36.
  return <span className={cn("flex shrink-0 self-start", className)}><button type="button" tabIndex={reach ? undefined : -1} onClick={onOpen} className="relative -m-1 rounded-full p-1"><span className="sr-only">{user.name}</span>{face}</button></span>;
}

/** The name above a message. */
export function AuthorName({ user: { name }, onOpen }: Props) {
  const phone = usePhone(), reach = use(Reach), look = "truncate text-base font-semibold", text = <span data-slot="message-author" title={name} className={look}>{name}</span>;
  if (!onOpen || phone) return text;
  // 24 px take the press.
  return <button type="button" tabIndex={reach ? undefined : -1} onClick={onOpen} className="relative -my-px flex min-w-0 rounded-sm py-px text-left hover:underline">{text}</button>;
}
