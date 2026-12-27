import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, useRef } from "react";
import { ApiError, call } from "@/api/client";
import { type Message, withoutFile } from "@/api/messages";
import { Ask } from "@/features/channels/Ask";
import type { File } from "@/lib/files";

type Props = Pick<ComponentProps<typeof Ask>, "open" | "back"> & {
  message: Message;
  file: File;
  /** `gone`: the message went with it. */
  onClose: (gone: boolean) => void;
};

/** Asks before a file goes. */
export function DeleteFile({ message, file, onClose, ...props }: Props) {
  const qc = useQueryClient(), gone = useRef(false);
  const remove = async () => {
    try {
      await call("file.delete", { file_id: file.id, sure: true });
    } catch (error) {
      // Somebody else was faster.
      if (!(error instanceof ApiError && error.code === "not_found")) throw error;
    }
    gone.current = message.text === "" && message.files.length === 1;
    withoutFile(qc, message, file.id);
  };
  return <Ask title={`Delete ${file.name}?`} text="It goes away for everyone." verb="Delete" onClose={() => onClose(gone.current)} onYes={remove} {...props} />;
}
