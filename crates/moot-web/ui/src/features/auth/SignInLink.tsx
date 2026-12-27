import type { ComponentProps } from "react";
import { CopyField } from "@/components/ui/copy-field";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { OnlyHere } from "@/features/invites/InvitePeople";
import { isLocal } from "@/lib/address";

type Props = Pick<ComponentProps<typeof Dialog>, "title" | "text" | "back"> & {
  open: boolean;
  url: string | undefined;
  /** Who is to have it. */
  care: string;
  onClose: () => void;
};

/** A new sign-in link: it is shown this once. */
export const SignInLink = ({ open, url, care, onClose, ...props }: Props) => (
  <Dialog open={open} once onOpenChange={onClose} buttons={<DialogClose>Done</DialogClose>} {...props}>
    {url && isLocal(url) && <OnlyHere />}
    {url && <CopyField label="Sign-in link" value={url} />}
    <p className="text-pretty">{care} Copy it now. You won’t see it again.</p>
  </Dialog>
);
