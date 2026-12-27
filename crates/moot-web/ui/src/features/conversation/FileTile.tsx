import { useState } from "react";
import type { Upload } from "@/api/uploads";
import { Button } from "@/components/ui/button";
import { Icon, type IconName } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { Progress } from "@/components/ui/progress";
import { size } from "@/lib/format";

/** What a file is, at a glance. */
export const iconOf = (type: string): IconName => (type.startsWith("image/") ? "image" : /^(video|audio)\//.test(type) ? "play" : "doc");

/** The name of a file on one line. A long one that does not fit is cut before its ending. */
export function FileName({ name }: { name: string }) {
  const dot = name.lastIndexOf("."), at = name.length > 16 && dot > 0 && name.length - dot <= 10 ? dot : name.length; // a short one stays whole, for who hears it
  return <span dir="auto" title={name} className="flex min-w-0 font-medium whitespace-pre"><span className="truncate">{name.slice(0, at)}</span>{name.slice(at)}</span>;
}

type Props = { upload: Upload; onAgain: () => void; onRemove: () => void };

/** A file on a message that is being written: on its way, there, or not. */
export function FileTile({ upload: { source, file, preview, part, failed }, onAgain, onRemove }: Props) {
  const { name, size: bytes, type } = file ?? source, [broken, setBroken] = useState(false); // a picture that this browser cannot show
  return (
    <li data-slot="file-tile" className="relative flex h-14 w-70 max-w-full items-center gap-2 overflow-hidden rounded-md border bg-code pl-2 text-sm max-sm:w-full">
      <span className="grid size-10 shrink-0 place-items-center overflow-hidden rounded-sm bg-accent text-muted-foreground">
        {preview && !broken ? <img src={preview} alt="" draggable={false} onError={() => setBroken(true)} className="size-full object-cover" /> : <Icon name={iconOf(type)} size={20} />}
      </span>
      <div className="min-w-0 flex-1">
        <FileName name={name} />
        <p className="truncate text-xs text-muted-foreground tabular-nums">{failed ? <span className="text-destructive">Upload failed.</span> : size(bytes)}</p>
      </div>
      <div className="flex shrink-0 pr-1 max-sm:pr-0">
        {failed && <Button size="sm" variant="ghost" aria-label={`Try again: ${name}`} className="text-link max-sm:px-2" onClick={onAgain}>Try again</Button>}
        <IconButton icon="close" label={`Remove ${name}`} size="sm" onClick={onRemove} />
      </div>
      {!file && !failed && <Progress value={Math.round(part * 100)} label={`Uploading ${name}`} className="absolute inset-x-0 bottom-0" />}
    </li>
  );
}
