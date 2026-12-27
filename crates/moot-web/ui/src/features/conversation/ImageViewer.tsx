import { Dialog as Base } from "@base-ui/react/dialog";
import { type KeyboardEvent, type MouseEvent, type ReactNode, type Ref, use, useEffect, useImperativeHandle, useRef, useState } from "react";
import type { Message } from "@/api/messages";
import { useBack } from "@/app/connection";
import type { Ask } from "@/app/later";
import { IconButton } from "@/components/ui/icon-button";
import { alone, Layer, Step, useLeaves } from "@/components/ui/layer";
import { addressOf, download, type File, kindOf } from "@/lib/files";
import { openedFrom } from "@/lib/focus";
import { moment, shortMoment } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { say } from "@/lib/say";
import { cn } from "@/lib/utils";

type Props = {
  /** As it is now. Without one there is nothing left to show, and it closes. */
  message: Message | undefined;
  /** Which of its pictures. */
  file: number | undefined;
  author: string;
  onFile: (file: number) => void;
  /** Asks whether it goes. `from`: the bin. Without it nobody here may delete it. */
  onDelete: ((file: File, from: Element) => void) | undefined;
  /** That question, which stands on top. While it `asks` the viewer stays, whatever happens to the picture. */
  question: ReactNode;
  asks: boolean;
  /** What has the focus when it closes, and the picture that opened it is gone. */
  back: () => Element | null;
};

/** White on the dark ground, in both themes, also below the mouse. */
const LOOK = "text-primary-foreground", BUTTON = cn(LOOK, "hover:bg-primary-foreground/15 active:bg-primary-foreground/25");

/** The pictures of a message, one at a time and as large as they fit: ui.md, section 5.9. `ref` opens it. */
export function ImageViewer({ ref, message, file, author, onFile, onDelete, question, asks, back }: Props & { ref: Ref<Ask> }) {
  const [open, setOpen] = useState(false), [lost, setLost] = useState<number>(), popup = useRef<HTMLDivElement>(null), opener = useRef<Element>(null), last = useRef(0), phone = usePhone();
  const left = useLeaves(popup, () => setOpen(false));
  useBack(() => setLost(undefined));
  useImperativeHandle(ref, (): Ask => ({ currentTarget }) => { opener.current = currentTarget; setLost(undefined); setOpen(true); });

  const pictures = message && !message.deleted_at ? message.files.filter((one) => kindOf(one) === "picture") : [], place = pictures.findIndex(({ id }) => id === file), count = pictures.length;
  // One that was deleted, here or by somebody else, makes room for the next in the same step: the bin stays what it is, and keeps the focus.
  const at = place < 0 ? Math.min(last.current, count - 1) : place;
  const shown = pictures[at], before = pictures[at - 1], after = pictures[at + 1];
  const go = (to: File | undefined) => {
    if (!to) return;
    onFile(to.id);
    say(`${to.name}, ${pictures.indexOf(to) + 1} of ${count}`);
  };
  useEffect(() => {
    if (!open) return;
    if (place >= 0) last.current = place;
    else if (shown) go(shown);
    else if (!asks) setOpen(false);
  }, [open, place, shown, asks]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (event.key === "ArrowLeft") go(before);
    if (event.key === "ArrowRight") go(after);
  };
  // Beside the picture is beside the dialog.
  const onClick = ({ target, currentTarget }: MouseEvent) => { if (currentTarget.contains(target as Element) && !(target as Element).closest("img, header, button")) setOpen(false); };

  return (
    <Base.Root open={open && (!!shown || asks)} onOpenChange={setOpen}>
      <Base.Portal container={use(Layer)}>
        <Base.Popup
          ref={popup}
          render={alone}
          data-slot="image-viewer"
          initialFocus={popup}
          finalFocus={() => left(openedFrom(opener.current) ?? back())}
          onKeyDown={onKeyDown}
          onClick={onClick}
          className={cn("fixed inset-0 z-50 flex flex-col bg-scrim-image pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pb-(--safe-bottom) pl-[env(safe-area-inset-left)] outline-none transition-opacity duration-(--base) scheme-dark data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:opacity-0", LOOK)}
        >
          <Step />
          {shown && message && (
            <>
              <header className="flex h-15 shrink-0 items-center gap-1 pr-3 pl-5 max-sm:pr-1 max-sm:pl-4">
                <div className="min-w-0 flex-1">
                  <Base.Title title={shown.name} dir="auto" className="truncate text-sm font-medium">{shown.name}</Base.Title>
                  {/* Of the two a long name is cut, and never the time. */}
                  <Base.Description className="flex text-xs whitespace-pre" title={`${author} · ${moment(message.created_at)}`}><span className="truncate">{author}</span> · {(phone ? shortMoment : moment)(message.created_at)}</Base.Description>
                </div>
                {onDelete && <IconButton icon="trash" label="Delete file" onClick={({ currentTarget }) => onDelete(shown, currentTarget)} className={BUTTON} />}
                <IconButton icon="download" label="Download" onClick={() => download(shown)} className={BUTTON} />
                <Base.Close render={<IconButton icon="close" label="Close" className={BUTTON} />} />
              </header>
              {/* On a phone the arrows stand below it, where a thumb is, and the picture has all of the width. Elsewhere it is in the middle, also when it is the only one and has no arrows. */}
              <div className="grid min-h-0 flex-1 grid-cols-[4rem_minmax(0,1fr)_4rem] grid-rows-[minmax(0,1fr)] items-center justify-items-center pb-4 max-sm:grid-rows-[minmax(0,1fr)_auto] max-sm:gap-y-2 max-sm:pb-2">
                <div className="flex size-full min-h-0 items-center justify-center max-sm:col-span-3 sm:order-2 sm:col-start-2">
                  {lost === shown.id ? <p className="text-sm">Can’t show this file</p>
                    : <img key={shown.id} src={addressOf(shown)} alt={shown.name} draggable={false} onError={() => setLost(shown.id)} className="max-h-full max-w-full rounded-sm object-contain" />}
                </div>
                {count > 1 && <IconButton icon="chevron-left" label="Picture before" disabled={!before} onClick={() => go(before)} className={cn(BUTTON, "sm:order-1")} />}
                {count > 1 && <span className="text-xs tabular-nums sm:sr-only">{at + 1} of {count}</span>}
                {count > 1 && <IconButton icon="chevron-right" label="Next picture" disabled={!after} onClick={() => go(after)} className={cn(BUTTON, "sm:order-3")} />}
              </div>
            </>
          )}
        </Base.Popup>
      </Base.Portal>
      {question}
    </Base.Root>
  );
}
