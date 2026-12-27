import type { RefObject } from "react";
import { ShortcutList } from "@/app/later";
import { Pane } from "@/app/Pane";
import { Dialog } from "@/components/ui/dialog";
import { openedFrom } from "@/lib/focus";

type Props = { open: boolean; onOpenChange: (open: boolean) => void; opener: RefObject<Element | null> };

/** Mod+/: every key there is. */
export const Shortcuts = ({ open, onOpenChange, opener }: Props) => (
  <Dialog title="Keyboard shortcuts" open={open} onOpenChange={onOpenChange} back={() => openedFrom(opener.current)}><Pane as="h2"><ShortcutList /></Pane></Dialog>
);
