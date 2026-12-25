import type { MouseEvent } from "react";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { Avatar, type Face } from "./avatar";

type Props = {
  user: Face;
  /** Without it nobody can press it. */
  onOpen?: (event: MouseEvent) => void;
  /** Tab stops here. */
  stop: boolean;
  className?: string;
};

/** The face beside a message. On a phone it is the button for who that is; a mouse can press it too, and there the name is the button. */
export function AuthorFace({ user, onOpen, stop, className }: Props) {
  const phone = usePhone(), face = <Avatar user={user} />;
  if (!onOpen) return <span className={cn("flex shrink-0 self-start", className)}>{face}</span>;
  if (!phone) return <span aria-hidden="true" onClick={onOpen} className={cn("flex shrink-0 cursor-pointer self-start", className)}>{face}</span>;
  // 44 px take the press.
  return <button type="button" aria-label={user.name} tabIndex={stop ? undefined : -1} onClick={onOpen} className={cn("relative flex shrink-0 self-start rounded-full before:absolute before:-inset-1", className)}>{face}</button>;
}

/** The name above a message. */
export function AuthorName({ user: { name }, onOpen, stop }: Props) {
  const phone = usePhone(), look = "truncate text-base font-semibold", text = <span data-slot="message-author" title={name} className={look}>{name}</span>;
  if (!onOpen || phone) return text;
  // 24 px take the press.
  return <button type="button" tabIndex={stop ? undefined : -1} onClick={onOpen} className="relative flex min-w-0 rounded-sm text-left before:absolute before:inset-x-0 before:-inset-y-0.5 hover:underline">{text}</button>;
}
