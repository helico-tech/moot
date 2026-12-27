import { use } from "react";
import type { Schema } from "@/api/client";
import { Icon } from "@/components/ui/icon";
import { base } from "@/lib/address";
import { Reach } from "@/lib/focus";
import { size } from "@/lib/format";
import { FileName, iconOf } from "./FileTile";

/** The files of a message, each a card that downloads it. */
export function FileLinks({ files }: { files: Schema<"File">[] }) {
  const stop = use(Reach) ? undefined : -1;
  return (
    <ul data-slot="message-files" aria-label="Files" className="mt-2 mb-1 flex max-w-170 flex-wrap gap-2">
      {files.map(({ id, name, type, size: bytes, url }) => (
        <li key={id} className="w-90 max-w-full">
          <a href={base() + url} download={name} tabIndex={stop} className="flex h-14 items-center gap-3 rounded-lg border bg-code px-3 text-sm transition-colors hover:bg-accent active:bg-pressed">
            <Icon name={iconOf(type)} size={20} className="text-muted-foreground" />
            <span className="min-w-0 flex-1">
              <FileName name={name} />
              <span className="block text-xs text-muted-foreground tabular-nums">{size(bytes)}</span>
            </span>
          </a>
        </li>
      ))}
    </ul>
  );
}
