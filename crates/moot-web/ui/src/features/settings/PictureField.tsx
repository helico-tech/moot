import { useEffect, useRef } from "react";
import type { Schema } from "@/api/client";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { PICTURES, square } from "./picture";

/** What was picked and is not saved. `null`: no picture any more. */
export type Picked = { file: File; url: string } | null;

type Props = { user: Schema<"User">; picked: Picked | undefined; setPicked: (picked: Picked | undefined) => void; /** Says why a picture cannot be used, or that there is nothing to say any more. */ setFailure: (text?: string) => void };

/** The picture of somebody, with the buttons that change it. Nothing is sent before the form is. */
export function PictureField({ user, picked, setPicked, setFailure }: Props) {
  const file = useRef<HTMLInputElement>(null), change = useRef<HTMLButtonElement>(null), face = picked === undefined ? user.avatar_url : picked?.url;
  useEffect(() => () => { if (picked) URL.revokeObjectURL(picked.url); }, [picked]);

  const pick = async (from: File) => {
    setFailure(undefined);
    try {
      const file = await square(from);
      setPicked({ file, url: URL.createObjectURL(file) });
    } catch {
      setFailure("That picture can’t be opened. Use a PNG, JPEG, GIF or WebP picture.");
    }
  };
  const remove = () => {
    change.current?.focus(); // the button goes, and the focus would go with it
    setPicked(user.avatar_url ? null : undefined);
  };
  return (
    <div role="group" aria-label="Picture" className="flex items-center gap-4">
      <Avatar user={{ ...user, avatar_url: face }} size={72} />
      <div className="flex flex-wrap gap-2">
        <Button ref={change} onClick={() => file.current?.click()}>Change picture</Button>
        {face && <Button variant="ghost" onClick={remove}>Remove</Button>}
      </div>
      <input
        ref={file}
        type="file"
        hidden
        accept={PICTURES}
        onChange={({ currentTarget }) => {
          const [one] = currentTarget.files ?? [];
          currentTarget.value = ""; // or the same one again would be no change
          if (one) void pick(one);
        }}
      />
    </div>
  );
}
