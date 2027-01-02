import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, type KeyboardEvent, type Ref, useEffect, useEffectEvent, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { call } from "@/api/client";
import type { Boot } from "@/api/events";
import { send } from "@/api/unsent";
import { addFiles, MOST, removeFile, sendWith, takeBack, type Upload, uploadAgain, useUploads } from "@/api/uploads";
import { LAYERS } from "@/app/back";
import { Icon } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { toast } from "@/components/ui/toast";
import { filesOf, useFileDrop } from "@/lib/drop";
import { taken } from "@/lib/esc";
import { focusPage, pageOf } from "@/lib/focus";
import { size } from "@/lib/format";
import { keep, kept } from "@/lib/kept";
import { pressed } from "@/lib/keys";
import { onTouch, usePhone } from "@/lib/phone";
import { type Channel, nameOf } from "./channels";
import { EmojiPicker } from "./EmojiPicker";
import { FileTile } from "./FileTile";
import { Typing, useTypists } from "./Typing";
import { useCompletions } from "./useCompletions";
import { measure, WriteBox } from "./WriteBox";

export type ComposerHandle = {
  /** Puts a text in the box that has lost its place, after what is there. The box has the focus, if nothing else has it. */
  take: (text: string) => void;
};

type Props = {
  ref?: Ref<ComposerHandle>;
  channel: Channel;
  boot: Boot;
  /** Writes in the thread of this message. */
  thread?: number;
  /** Up in the empty box. Says whether there is something to edit. */
  onEditLast: () => boolean;
};

/** The others hear that somebody writes this often at most, in ms. */
const TELL = 3_000;

/** Where a message stays that is not sent, and the box that its files are in. */
export const draftKey = (channel: number, thread?: number) => (thread === undefined ? `draft.${channel}` : `draft.${channel}.${thread}`);
/** A text that has lost its place, after what is there. */
export const after = (text: string, more: string) => (text.trim() ? `${text}\n\n${more}` : more);

/** What one writes in. What is typed stays, with its channel or its thread, until it is sent. */
export function Composer({ ref, channel, boot, thread, onEditLast }: Props) {
  const { id } = channel, qc = useQueryClient(), box = useRef<HTMLTextAreaElement>(null);
  const draft = draftKey(id, thread), [text, setText] = useState(() => kept(draft) ?? ""), { uploads, go, sent } = useUploads(draft), waits = go !== undefined;
  const { shown } = measure(text, boot), completing = useCompletions(box, channel, boot);
  const type = (now: string) => { setText(now); keep(draft, now); };
  // Of a thread nobody hears.
  const typists = useTypists(id, boot), told = useRef(-Infinity);
  const onText = (now: string) => {
    type(now);
    if (thread !== undefined || !now.trim() || Date.now() - told.current < TELL) return;
    told.current = Date.now();
    void call("typing.start", { channel: id }).catch(() => {}); // the next letter says it again
  };
  useImperativeHandle(ref, () => ({
    take: (more) => {
      const page = pageOf(box.current), on = document.activeElement;
      takeBack(draft); // it is another text now
      if (more) type(after(text, more));
      if (on === document.body || on === page) focusPage(page);
    },
  }));
  const write = () => { if (!onTouch()) box.current?.focus(); };
  const says = (text: string) => toast(text, { kind: "error" }), tooMany = (left = 0) => says(`You can add ${MOST} files at a time.${left ? ` ${left} ${left === 1 ? "was" : "were"} left out.` : ""}`);
  const submit = () => {
    if (uploads.length > MOST) return tooMany(); // with those of a thread that is gone
    // Also when they are somewhere else by then.
    sendWith(draft, (files) => {
      keep(draft, "");
      send(qc, boot.me.user.id, id, shown, thread, files);
    });
    write();
  };
  const [before, setBefore] = useState(sent);
  if (before !== sent) { // the message has gone
    setBefore(sent);
    setText("");
  }

  const add = (files: File[], folders = false) => {
    const fit = files.filter((file) => file.size > 0 && file.size <= boot.max_upload), room = Math.max(0, MOST - uploads.length);
    if (folders) says("You can add files, but no folders.");
    for (const file of files) if (!fit.includes(file)) says(file.size ? `${file.name} is too big. The limit is ${size(boot.max_upload)}.` : `${file.name} is empty.`);
    if (fit.length > room) tooMany(fit.length - room);
    addFiles(draft, fit.slice(0, room));
    write();
  };
  const take = (data: DataTransfer) => { const { files, folders } = filesOf(data); add(files, folders); };
  const over = useFileDrop(box, !waits, take);

  // Before the pane or the conversation can take this Esc for theirs, and after what lies above the page.
  const onEsc = useEffectEvent((event: globalThis.KeyboardEvent) => {
    if (event.key !== "Escape" || event.isComposing || taken.has(event) || document.querySelector(LAYERS)) return;
    taken.add(event);
    takeBack(draft);
  });
  useEffect(() => {
    if (!waits) return;
    window.addEventListener("keydown", onEsc, { capture: true });
    return () => window.removeEventListener("keydown", onEsc, { capture: true });
  }, [waits]);

  // Who opens a conversation can write at once, unless they are somewhere already. Who opens a thread comes from there.
  useEffect(() => {
    const field = box.current!;
    field.setSelectionRange(field.value.length, field.value.length); // after the draft
    if (!onTouch() && (thread !== undefined || document.activeElement?.matches("body, main"))) field.focus();
  }, []);

  const onKey = (event: KeyboardEvent) => {
    if (!text && pressed(event, "Up") && onEditLast()) event.preventDefault();
  };

  return (
    <>
      <ComposerBox
        box={box} boot={boot} to={nameOf(channel, boot)} inThread={thread !== undefined} text={text} onText={onText} typists={thread === undefined ? typists : undefined} onSubmit={submit} onKey={onKey} completing={completing}
        uploads={uploads} busy={waits} onAdd={add} onFiles={take}
        onAgain={(key) => { uploadAgain(draft, key); write(); }}
        onRemove={(key) => { removeFile(draft, key); write(); }}
      />
      {over && <DropArea>{thread !== undefined ? "Drop files to add them to your reply" : channel.kind === "dm" ? "Drop files to add them to your message" : `Drop files to add them to #${channel.name}`}</DropArea>}
    </>
  );
}

/** A scrim over the whole conversation, while somebody holds files above it. */
const DropArea = ({ children }: { children: string }) => (
  <div data-slot="drop-area" role="presentation" className="absolute inset-0 z-30 bg-background p-2">
    <div className="pointer-events-none flex size-full flex-col items-center justify-center gap-3 rounded-lg border-2 border-dashed border-brand bg-brand-soft p-6 text-center">
      <Icon name="paperclip" size={24} className="text-link" />
      <p className="text-title text-balance wrap-anywhere">{children}</p>
    </div>
  </div>
);

/** The space around the tiles, in px. They fade in it, as the list of messages does at its ends. */
const EDGE = 8;

/** The files: three rows of them, and of a fourth one the top, so that one sees that there is more. The one that failed last, or else the one on its way, is always in view when that begins. */
function Tiles({ uploads, onAgain, onRemove }: Pick<BoxProps, "onAgain" | "onRemove"> & { uploads: Upload[] }) {
  const list = useRef<HTMLUListElement>(null);
  const { key } = uploads.findLast(({ failed }) => failed) ?? uploads.find(({ file }) => !file) ?? {};
  useLayoutEffect(() => {
    const all = list.current!, tile = all.children[uploads.findIndex((one) => one.key === key)] as HTMLElement | undefined;
    // Not `scrollIntoView`, which would also move the page around it.
    if (tile) all.scrollTop = Math.min(tile.offsetTop - EDGE, Math.max(all.scrollTop, tile.offsetTop + tile.offsetHeight + EDGE - all.clientHeight));
  }, [key]);
  return (
    <ul ref={list} aria-label="Files" className="relative flex max-h-[min(--spacing(54),calc(var(--screen)*.3))] scroll-py-2 flex-wrap gap-2 overflow-y-auto mask-[linear-gradient(transparent,black_8px_calc(100%-8px),transparent)] p-2 max-sm:-order-2 max-sm:col-span-full">
      {uploads.map((upload) => <FileTile key={upload.key} upload={upload} onAgain={() => onAgain(upload.key)} onRemove={() => onRemove(upload.key)} />)}
    </ul>
  );
}

type BoxProps = Pick<ComponentProps<typeof WriteBox>, "box" | "boot" | "text" | "onText" | "onSubmit" | "onKey" | "completing" | "onFiles"> & {
  /** "#general", "Daan Visser" */
  to: string;
  inThread?: boolean;
  /** The names of who else writes here. */
  typists?: string[];
  uploads?: Upload[];
  /** Send was pressed, and it waits for the files. */
  busy?: boolean;
  onAdd: (files: File[]) => void;
  onAgain: (key: number) => void;
  onRemove: (key: number) => void;
};

/** What it looks like. `onSubmit` comes only with a message that can go. */
export function ComposerBox({ to, inThread = false, typists = [], text, uploads = [], busy = false, onSubmit, onAdd, onAgain, onRemove, ...props }: BoxProps) {
  const { shown, left } = measure(text, props.boot), ready = (shown !== "" || uploads.length > 0) && left >= 0, submit = () => { if (ready && !busy) onSubmit(); };
  const phone = usePhone(), typing = typists.length > 0 && <Typing who={typists} />;
  const files = useRef<HTMLInputElement>(null);
  const insert = (what: (before: string) => string) => {
    const field = props.box.current!;
    field.focus();
    document.execCommand("insertText", false, what(field.value.slice(0, field.selectionStart))); // as if it was typed
  };
  const [picking, setPicking] = useState(false);
  return (
    <div className="relative shrink-0 px-(--gutter) max-sm:pb-2">
      {/* A phone has no line below: there it lies over the end of the list, and moves nothing. */}
      {phone && typing && <div className="absolute inset-x-0 bottom-full flex h-6 items-center bg-background px-(--gutter) text-xs text-faint">{typing}</div>}
      <WriteBox
        {...props}
        label={inThread ? "Reply in thread" : `Message ${to}`}
        placeholder={inThread ? "Reply…" : `Message ${to}`}
        text={text}
        busy={busy}
        onSubmit={submit}
        // On a phone all is in one row, the files above it. The line lies over it, so that its 44 px are all for the button.
        className="max-sm:grid max-sm:grid-cols-[auto_minmax(0,1fr)_auto_auto] max-sm:items-end max-sm:[&_:is(textarea,textarea+span)]:pl-0 max-sm:rounded-[22px] max-sm:border-0 max-sm:before:pointer-events-none max-sm:before:absolute max-sm:before:inset-0 max-sm:before:rounded-[inherit] max-sm:before:border max-sm:before:border-inherit"
        start={!phone && typing}
        below={!onTouch() && (busy ? <p className="shrink-0">Waiting for the upload. Esc to cancel</p> : text && <p className="shrink-0">Shift+Enter for a new line</p>)}
        above={uploads.length > 0 && <Tiles uploads={uploads} onAgain={onAgain} onRemove={onRemove} />}
        lineClass="max-sm:hidden"
      >
        <div className="flex shrink-0 justify-between max-sm:contents sm:px-2 sm:pb-1.5">
          <div className="flex max-sm:contents">
            <IconButton icon="paperclip" label={`Add files${inThread ? " in thread" : ""}`} size="sm" disabled={busy} onClick={() => files.current!.click()} className="max-sm:-order-1" />
            <input ref={files} type="file" multiple hidden onChange={({ currentTarget: field }) => { onAdd([...field.files!]); field.value = ""; }} />
            <div className="flex">
              <IconButton icon="at" label={`Mention someone${inThread ? " in thread" : ""}`} size="sm" disabled={busy} onClick={() => insert((before) => (/(^|\s)$/.test(before) ? "@" : " @"))} className="max-sm:hidden" />
              <EmojiPicker
                open={picking}
                setOpen={setPicking}
                align="start"
                trigger={<IconButton icon="smile" label={`Add an emoji${inThread ? " in thread" : ""}`} size="sm" disabled={busy} className="aria-expanded:bg-accent" />}
                back={() => props.box.current}
                onPick={(emoji) => insert(() => emoji)}
              />
            </div>
          </div>
          {/* On a phone a circle of 36 px in the 44 px that take the press. */}
          <IconButton icon="send" label={inThread ? "Send to thread" : "Send"} size="sm" variant="primary" disabled={!ready} loading={busy} onClick={submit} className="max-sm:rounded-full max-sm:border-4 max-sm:bg-clip-padding" />
        </div>
      </WriteBox>
    </div>
  );
}
