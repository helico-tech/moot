import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Schema } from "./client";
import { addFiles, dropUploads, type Fallen, moveFiles, onFallen, removeFile, sendWith, takeBack, type Upload, uploadAgain, useUploads } from "./uploads";

// No component is there to ask: the hook only reads.
vi.mock("react", async (real) => ({ ...(await real<object>()), useSyncExternalStore: (_: unknown, now: () => unknown) => now() }));

type Asked = { name: string; stopped: boolean; part: (loaded: number) => void; answer: () => void; refuse: (status: number) => void; lose: () => void };
let asked: Asked[] = [], ids = 0, deleted: number[] = [], sent: number[] = []; // `sent`: on a message, whoever sent it

beforeEach(() => {
  asked = [];
  ids = 0;
  deleted = [];
  sent = [];
  vi.stubGlobal("fetch", (url: string, { body }: { body: string }) => {
    const { file_id, only_unsent } = JSON.parse(body) as { file_id: number; only_unsent?: boolean };
    if (url.endsWith("/file.delete") && !(only_unsent && sent.includes(file_id))) deleted.push(file_id);
    return Promise.resolve(Response.json({}));
  });
  vi.stubGlobal("XMLHttpRequest", class {
    upload: { onprogress?: (event: { loaded: number; total: number }) => void } = {};
    status = 0; responseText = ""; url = "";
    onload = () => {}; onerror = () => {}; onabort = () => {};
    getResponseHeader() { return null; }
    open(_: string, url: string) { this.url = url; }
    end(status: number, body: object) { this.status = status; this.responseText = JSON.stringify(body); this.onload(); }
    one?: Asked;
    abort() { this.one!.stopped = true; this.onabort(); }
    send() {
      const name = new URL(this.url, "http://x").searchParams.get("name")!;
      this.one = {
        name, stopped: false,
        part: (loaded) => this.upload.onprogress?.({ loaded, total: 1 }),
        answer: () => this.end(200, { id: ++ids, name, url: `/test/files/${ids}/${name}` }),
        refuse: (status) => this.end(status, { error: { code: "unavailable", message: "No." } }),
        lose: () => this.onerror(),
      };
      asked.push(this.one);
    }
  });
});
afterEach(() => { for (const channel of [1, 2]) dropUploads(channel); vi.unstubAllGlobals(); });

const settle = () => new Promise((later) => setTimeout(later));
const add = (at: string, ...names: string[]) => { addFiles(at, names.map((name) => new File(["x"], name))); return settle(); };
const state = ({ file, failed, part, source }: Upload) => `${source.name} ${file ? `is ${file.id}` : failed ? "failed" : part}`;
const shows = (at: string) => useUploads(at).uploads.map(state);
const did = async (act: () => void) => { act(); await settle(); };

test("files go up one after the other, in their order, and the message waits for the last one", async () => {
  await add("draft.1", "a", "b");
  expect([shows("draft.1"), asked.map(({ name }) => name)]).toEqual([["a 0", "b 0"], ["a"]]);
  asked[0]!.part(0.4);
  expect(shows("draft.1")).toEqual(["a 0.4", "b 0"]);

  const gone: Schema<"File">[][] = [];
  sendWith("draft.1", (files) => gone.push(files));
  await did(() => asked[0]!.answer());
  expect([gone, useUploads("draft.1").go !== undefined, asked.map(({ name }) => name)]).toEqual([[], true, ["a", "b"]]);
  await did(() => asked[1]!.answer());
  expect(gone.map((files) => files.map(({ id }) => id))).toEqual([[1, 2]]);
  expect([shows("draft.1"), useUploads("draft.1").go, useUploads("draft.1").sent]).toEqual([[], undefined, 1]);

  sendWith("draft.1", (files) => gone.push(files)); // only text
  expect(gone.at(-1)).toEqual([]);
});

test("the message does not go when it is taken back, when a file goes from it, and when one fails", async () => {
  const go = vi.fn(), fallen: Fallen[] = [], stop = onFallen((one) => fallen.push(one));
  await add("draft.1.7", "a", "b", "c");
  sendWith("draft.1.7", go);
  takeBack("draft.1.7");
  await did(() => asked[0]!.answer());
  sendWith("draft.1.7", go);
  await did(() => removeFile("draft.1.7", useUploads("draft.1.7").uploads[1]!.key));
  expect([asked[1]!.stopped, shows("draft.1.7"), fallen]).toEqual([true, ["a is 1", "c 0"], []]);
  sendWith("draft.1.7", go);
  await did(() => asked[2]!.lose());
  expect([shows("draft.1.7"), useUploads("draft.1.7").go, go.mock.calls]).toEqual([["a is 1", "c failed"], undefined, []]);
  expect(fallen.map(({ channel, thread, held }) => [channel, thread, held])).toEqual([[1, 7, true]]);

  await did(() => uploadAgain("draft.1.7", useUploads("draft.1.7").uploads[1]!.key));
  await did(() => asked[3]!.refuse(507));
  expect(fallen.map(({ held }) => held)).toEqual([true, false]);
  sendWith("draft.1.7", go); // tries it once more by itself
  await settle();
  await did(() => asked[4]!.answer());
  expect([go.mock.calls.length, asked.length]).toEqual([1, 5]);
  stop();
});

test("what is taken off after it was there goes from the server too, and what is sent does not", async () => {
  await add("draft.1", "a", "b");
  await did(() => asked[0]!.answer());
  await did(() => asked[1]!.answer());
  await did(() => removeFile("draft.1", useUploads("draft.1").uploads[0]!.key));
  expect([shows("draft.1"), deleted]).toEqual([["b is 2"], [1]]);
  sendWith("draft.1", () => {});
  dropUploads(1);
  expect(deleted).toEqual([1]);
});

test("the files of a thread that is gone go on in the channel, also the one on its way", async () => {
  await add("draft.1.7", "a", "b");
  await add("draft.1", "c");
  moveFiles("draft.1.7", "draft.1", [{ id: 90, name: "sent" } as Schema<"File">]);
  expect([shows("draft.1.7"), shows("draft.1")]).toEqual([[], ["c 0", "sent is 90", "a 0", "b 0"]]);
  await did(() => asked[0]!.answer());
  await did(() => asked[1]!.answer());
  await did(() => asked[2]!.answer());
  expect([shows("draft.1"), asked.length]).toEqual([["c is 2", "sent is 90", "a is 1", "b is 3"], 3]);
});

test("a file that another tab has sent stays on its message", async () => {
  const file = (id: number) => ({ id, name: "plan" } as Schema<"File">);
  moveFiles("draft.1.7", "draft.1", [file(90), file(91), file(92)]);
  sent = [90, 91];
  await did(() => removeFile("draft.1", useUploads("draft.1").uploads[0]!.key));
  await did(() => dropUploads(1));
  expect([shows("draft.1"), deleted]).toEqual([[], [92]]);
});

test("when the one on its way from a thread that is gone is taken off, the next one starts", async () => {
  await add("draft.1.7", "a", "b");
  moveFiles("draft.1.7", "draft.1");
  await did(() => removeFile("draft.1", useUploads("draft.1").uploads[0]!.key));
  expect([shows("draft.1"), asked.map(({ name, stopped }) => [name, stopped])]).toEqual([["b 0"], [["a", true], ["b", false]]]);
  await did(() => asked[1]!.answer());
  expect([shows("draft.1"), asked.length]).toEqual([["b is 1"], 2]);
});

test("of a channel that one is out of nothing stays, and of another one all of it", async () => {
  for (const at of ["draft.1", "draft.1.7", "draft.11", "draft.2"]) await add(at, "a");
  dropUploads(1);
  await settle();
  expect(["draft.1", "draft.1.7", "draft.11", "draft.2"].map((at) => shows(at).length)).toEqual([0, 0, 1, 1]);
  expect(asked.map(({ stopped }) => stopped)).toEqual([true, true, false, false]);
  dropUploads(11);
});
