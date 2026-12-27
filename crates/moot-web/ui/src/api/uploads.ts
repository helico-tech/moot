import { useSyncExternalStore } from "react";
import { call, type Schema, upload } from "./client";

/* The files of messages that are being written: ui.md, section 5.4, "Files". They are here and not in the message box, so that an upload goes on while one looks at another conversation. A page that is loaded again has none of them. */

/** One of them. `file`: the server has all of it. */
export type Upload = {
  key: number;
  source: File;
  /** An address of the picture that only this page knows. */
  preview?: string;
  /** How much of it is on its way, from 0 to 1. */
  part: number;
  file?: Schema<"File">;
  failed?: boolean;
};
type Go = (files: Schema<"File">[]) => void;
/** Those of one message box. `go`: somebody has pressed Send, and it waits for the last one. `sent`: how many messages have gone from here. */
type Box = { uploads: Upload[]; go?: Go; sent: number };
/** One that did not get through. `held`: a message was waiting for it, and has not gone. */
export type Fallen = { channel: number; thread: number | null; why: unknown; held: boolean };

/** The most files on one message. */
export const MOST = 10;

/** By where the text of the message is kept: `draft.<channel>`, and `draft.<channel>.<thread>`. */
const boxes = new Map<string, Box>(), NONE: Box = { uploads: [], sent: 0 };
const running = new Map<number, AbortController>(); // by key
const watching = new Set<() => void>(), hearing = new Set<(one: Fallen) => void>();
let count = 0;

const listenTo = <T,>(all: Set<T>) => (one: T) => { all.add(one); return () => { all.delete(one); }; };
const watch = listenTo(watching);
/** Hears of each upload that failed, until what it returns is called. */
export const onFallen = listenTo(hearing);

const boxAt = (at: string) => boxes.get(at) ?? NONE;
const whereIs = (key: number) => [...boxes].find(([, { uploads }]) => uploads.some((one) => one.key === key))?.[0];
function put(at: string, now: Partial<Box>) {
  boxes.set(at, { ...boxAt(at), ...now });
  for (const changed of watching) changed();
}
const patch = (at: string, key: number, now: Partial<Upload>) => put(at, { uploads: boxAt(at).uploads.map((one) => (one.key === key ? { ...one, ...now } : one)) });

export const useUploads = (at: string) => useSyncExternalStore(watch, () => boxAt(at));

/** Puts files in the message box. They go up at once, whatever becomes of the message. */
export function addFiles(at: string, files: File[]) {
  const more = files.map((source): Upload => ({ key: ++count, source, part: 0, ...(source.type.startsWith("image/") && { preview: URL.createObjectURL(source) }) }));
  put(at, { uploads: [...boxAt(at).uploads, ...more] });
  work(at);
}

/** One at a time, in the order in which they stand: the first one is there first. */
function work(at: string) {
  const { uploads, go } = boxAt(at), next = uploads.find(({ file, failed }) => !file && !failed);
  if (uploads.some(({ key }) => running.has(key))) return;
  if (!next) {
    if (!go) return;
    if (uploads.some(({ failed }) => failed)) return put(at, { go: undefined });
    put(at, { uploads: [], go: undefined, sent: boxAt(at).sent + 1 });
    uploads.forEach(forget);
    return go(uploads.map(({ file }) => file!));
  }
  const { key, source } = next, stop = new AbortController(), here = () => whereIs(key); // the thread that it was for can be gone by then: `moveFiles`
  running.set(key, stop);
  upload(source, (part) => { const at = here(); if (at) patch(at, key, { part }); }, stop.signal).then((file) => {
    const at = here();
    if (at) patch(at, key, { file });
    else discard(file);
  }, (why: unknown) => {
    const at = here();
    if (!at) return; // nobody wants it any more
    patch(at, key, { failed: true, part: 0 });
    const [, channel, thread] = at.split("."), held = boxAt(at).go !== undefined;
    for (const heard of hearing) heard({ channel: Number(channel), thread: thread === undefined ? null : Number(thread), why, held });
  }).finally(() => {
    running.delete(key);
    work(here() ?? at);
  });
}

/** Sends the message once all of its files are in. What has failed is tried once more. */
export function sendWith(at: string, go: Go) {
  put(at, { go, uploads: boxAt(at).uploads.map((one) => ({ ...one, failed: false })) });
  work(at);
}

/** Tries one that failed once more. */
export function uploadAgain(at: string, key: number) {
  patch(at, key, { failed: false });
  work(at);
}

/** The message does not go by itself any more. */
export const takeBack = (at: string) => { if (boxAt(at).go) put(at, { go: undefined }); };

const forget = ({ key, preview }: Upload) => {
  running.get(key)?.abort();
  if (preview) URL.revokeObjectURL(preview);
};

/** Nobody sends it any more. When this does not get through, the server throws it away after a day. `only_unsent`: another tab can have it too, and have sent it. */
const discard = (file: Schema<"File">) => void call("file.delete", { file_id: file.id, only_unsent: true, sure: true }).catch(() => {});

/** Takes a file off the message. That is another message then, so it does not go by itself. */
export function removeFile(at: string, key: number) {
  const { uploads } = boxAt(at), gone = uploads.filter((one) => one.key === key);
  put(at, { uploads: uploads.filter((one) => !gone.includes(one)), go: undefined });
  gone.forEach((one) => { forget(one); if (one.file) discard(one.file); });
  work(at); // the one on its way can have come from another box, and then its end does not find this one
}

/** Nobody writes `from` there any more: its files go on in another box, with those of messages from there that were not sent. */
export function moveFiles(from: string, to: string, more: Schema<"File">[] = []) {
  const { uploads } = boxAt(from), sent = more.map((file): Upload => ({ key: ++count, source: new File([], file.name, { type: file.type }), part: 1, file }));
  if (!uploads.length && !sent.length) return;
  put(from, { uploads: [], go: undefined });
  put(to, { uploads: [...boxAt(to).uploads, ...sent, ...uploads], go: undefined });
  work(to);
}

/** Nobody may have here any more what was being written in this channel. */
export function dropUploads(channel: number) {
  for (const [at, { uploads }] of boxes) if (`${at}.`.startsWith(`draft.${channel}.`)) {
    put(at, { uploads: [], go: undefined });
    uploads.forEach((one) => { forget(one); if (one.file) discard(one.file); });
  }
}
