import { type MouseEvent, type ReactNode, use, useRef, useState } from "react";
import type { Message } from "@/api/messages";
import { useBack } from "@/app/connection";
import { FileName, iconOf } from "@/components/ui/file-name";
import { Icon } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuLine } from "@/components/ui/menu";
import { addressOf, download, type File, kindOf, roomFor, rows } from "@/lib/files";
import { front, pageOf, Reach } from "@/lib/focus";
import { size } from "@/lib/format";
import { cn } from "@/lib/utils";

/** What one can do with the files of a message. */
export type Filing = {
  me: number;
  /** Then one can delete those of others too. */
  admin: boolean;
  /** Shows a picture large. `from`: what was pressed. */
  onOpen: (message: Message, file: File, from: Element, keyed: boolean) => void;
  /** Asks, and deletes it. `keyed`: with a key, and the message has the focus again. */
  onDelete: (message: Message, file: File, keyed: boolean) => void;
  /** A film or a sound plays, or does not any more. Two of one message can play at once. */
  onPlays: (message: Message, file: File, plays: boolean) => void;
};

/** `live`: the server has the message. Until then its files are not deleted from here: they are taken off it, or go with it. */
type Props = Filing & { message: Message; live: boolean };

/** Below the text of a message: ui.md, section 6, "Files". */
export function Files({ message, ...filing }: Props) {
  const { files } = message, one = files.filter((file) => kindOf(file) === "picture").length === 1;
  return (
    <div data-slot="message-files" role="group" aria-label="Files" className={cn("mb-1 flex flex-col items-start gap-2", message.text ? "mt-2" : "mt-1")}>
      {rows(files).map((row) => {
        const [first] = row, kind = kindOf(first!);
        if (kind !== "picture") return <Alone key={first!.id} file={first!} message={message} {...filing} />;
        return (
          <ul key={first!.id} aria-label="Pictures" className="flex w-full flex-wrap gap-1">
            {row.map((file) => <Picture key={file.id} file={file} alone={one} message={message} {...filing} />)}
          </ul>
        );
      })}
    </div>
  );
}

type OneProps = Props & { file: File };

/** What shows only with the mouse or the focus there. A finger has no hover. */
const HOVER = "opacity-0 group-hover/file:opacity-100 has-focus-visible:opacity-100 has-data-popup-open:opacity-100 pointer-coarse:opacity-100";
/** Over a picture or a film. */
const CORNER = cn("absolute top-1 right-1 rounded-md", HOVER);

/** Whether it did not load. With the connection back it is asked for once more. */
function useLost() {
  const [lost, setLost] = useState(false);
  useBack(() => setLost(false));
  return [lost, () => setLost(true)] as const;
}

/** Its room is there before it is. Alone it has its own shape, and among others it is a square. */
function Picture({ file, alone, ...of }: OneProps & { alone: boolean }) {
  const { width, height, cover } = roomFor(file), [here, setHere] = useState(false), [lost, onError] = useLost(), stop = use(Reach) ? undefined : -1;
  const open = ({ currentTarget, detail }: MouseEvent) => of.onOpen(of.message, file, currentTarget, detail === 0);
  return (
    // In a narrow column two of them stand side by side all the same.
    <li className={cn("group/file relative max-w-full", alone ? "min-h-20 min-w-20" : "aspect-square w-[min(10rem,calc(50%-2px))]")} style={alone ? { width, aspectRatio: `${width} / ${height}` } : undefined}>
      {lost ? <Lost file={file} /> : (
        <button type="button" data-slot="picture" tabIndex={stop} aria-label={`Open ${file.name}`} title={file.name} onClick={open} className={cn("block size-full overflow-hidden rounded-lg border", (!here || !cover) && "bg-accent")}>
          <img src={addressOf(file)} alt="" loading="lazy" decoding="async" draggable={false} onLoad={() => setHere(true)} onError={onError} className={cn("size-full", cover || !alone ? "object-cover" : "object-scale-down")} />
        </button>
      )}
      {/* With a finger it is in the viewer: here it would lie on the picture. */}
      <span className={cn(CORNER, !lost && "pointer-coarse:hidden")}><FileMenu file={file} over={!lost} {...of} /></span>
    </li>
  );
}

/** In the room of a picture or a film that did not come, so that nothing moves. */
const Lost = ({ file, wide = false }: { file: File; wide?: boolean }) => (
  <div className={cn("flex size-full items-center justify-center overflow-hidden rounded-lg border bg-code px-3 text-sm", wide ? "gap-3" : "flex-col text-center")}>
    <Icon name={iconOf(file.type)} size={20} className="text-muted-foreground" />
    <div className={cn("flex min-w-0 flex-col", wide ? "flex-1 items-start" : "w-full items-center")}>
      <FileName name={file.name} centered={!wide} />
      <span className="text-xs text-muted-foreground">Can’t show this file</span>
    </div>
  </div>
);

/** All that is no picture. */
function Alone({ file, ...of }: OneProps) {
  const [lost, onError] = useLost(), stop = use(Reach) ? undefined : -1, kind = kindOf(file), quiet = () => of.onPlays(of.message, file, false);
  const player = { src: addressOf(file), title: file.name, "aria-label": file.name, tabIndex: stop, controls: true, preload: "metadata", onError, onPlay: () => of.onPlays(of.message, file, true), onPause: quiet } as const;
  if (kind === "video") {
    return (
      <div className="group/file relative aspect-video w-100 max-w-full">
        {lost ? <Lost file={file} /> : <video {...player} playsInline className="size-full rounded-lg bg-scrim-image object-contain" />}
        <span className={CORNER}><FileMenu file={file} over={!lost} {...of} /></span>
      </div>
    );
  }
  if (kind === "sound") {
    return (
      <Row file={file} {...of} className="w-107 max-w-full pr-px" /* its ⋯ stands under those of the cards, which have a border */>
        {lost ? <Lost file={file} wide /> : <audio {...player} className="h-14 w-full min-w-0" />}
      </Row>
    );
  }
  // What a browser would run is only ever saved. A PDF it shows by itself.
  const way = file.type === "application/pdf" ? { target: "_blank", rel: "noopener noreferrer" } : { download: file.name };
  return (
    <Row file={file} {...of} card className="w-90 max-w-full rounded-lg border bg-code">
      <a href={addressOf(file)} {...way} tabIndex={stop} className="flex h-full min-w-0 flex-1 items-center gap-3 rounded-lg px-3 text-sm -outline-offset-2 transition-colors hover:bg-accent active:bg-pressed">
        <Icon name={iconOf(file.type)} size={20} className="text-muted-foreground" />
        <span className="min-w-0 flex-1">
          <FileName name={file.name} />
          <span className="block text-xs text-muted-foreground tabular-nums">{size(file.size)}</span>
        </span>
      </a>
    </Row>
  );
}

/** 56 px high, with what one can do at its end. */
function Row({ file, card = false, className, children, ...of }: OneProps & { card?: boolean; className: string; children: ReactNode }) {
  const stop = use(Reach) ? undefined : -1;
  return (
    <div role="group" aria-label={file.name} className={cn("group/file flex h-14 items-center", className)}>
      {children}
      <span className={cn("flex shrink-0", card && "px-1.5 max-sm:px-0", HOVER)}>
        {/* A finger has it in the menu, and there is more room for the name. */}
        {card && <IconButton icon="download" label={`Download ${file.name}`} size="sm" tabIndex={stop} onClick={() => download(file)} className="pointer-coarse:hidden" />}
        <FileMenu file={file} {...of} />
      </span>
    </div>
  );
}

/** `over`: it lies on something with colours of its own. */
function FileMenu({ file, message, live, me, admin, onDelete, over = false }: OneProps & { over?: boolean }) {
  const stop = use(Reach) ? undefined : -1, deletes = live && (admin || file.user_id === me), page = useRef<Element | null>(null), asks = useRef(false);
  return (
    <Menu
      align="end"
      onOpenChange={(opens) => { if (opens) asks.current = false; }}
      back={(how) => !asks.current && (how === "keyboard" || front(page.current))} // the question takes it itself
      trigger={<IconButton ref={(button) => { page.current = pageOf(button) ?? page.current; }} icon="more" label={`More about ${file.name}`} size="sm" tabIndex={stop} variant={over ? "outline" : "ghost"} />}
    >
      <MenuItem icon="download" onClick={() => download(file)}>Download</MenuItem>
      {deletes && <MenuLine />}
      {deletes && <MenuItem icon="trash" danger onClick={({ detail }) => { asks.current = true; onDelete(message, file, detail === 0); }}>Delete file</MenuItem>}
    </Menu>
  );
}
