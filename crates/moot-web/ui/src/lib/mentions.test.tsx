import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { expect, test } from "vitest";
import { Reach } from "./focus";
import { MessageText } from "./markdown";
import { channelsIn, type Names, NamesContext } from "./mentions";

const person = (id: number, name: string, deactivated_at: number | null = null) => ({ id, name, deactivated_at });
const names: Names = {
  me: 1,
  people: new Map([["sanne", person(1, "Sanne")], ["anna", person(2, "Anna")], ["ben", person(3, "Ben")], ["anna-lee", person(4, "Anna Lee")], ["anna.lee", person(5, "Another")], ["gus", person(6, "Gus", 9)]]),
  channels: new Map([["general", 1], ["été-2025", 7], ["2nd_floor-", 8]]),
  everyone: true,
};
const html = (text: string, named?: number[], more: Partial<Names> = {}) =>
  renderToStaticMarkup(<MemoryRouter><NamesContext value={{ ...names, ...more }}><MessageText text={text} named={named} /></NamesContext></MemoryRouter>);
/** What is written on the chips. */
const chips = (...of: Parameters<typeof html>) => Array.from(html(...of).matchAll(/data-slot="mention"[^>]*>([^<]*)</g), ([, text]) => text);
const links = (text: string) => Array.from(html(text).matchAll(/<a href="([^"]*)"[^>]*>([^<]*)</g), ([, to, text]) => [to, text]);

// The table of contract.md, section 6. crates/moot-server/src/mentions.rs has the same one.
test.each<[string, string[]]>([
  ["hi @anna", ["@anna"]],
  ["@Anna, look", ["@Anna"]],
  ["@anna.", ["@anna"]],
  ["@anna's turn", ["@anna"]],
  ["(@anna) **@ben**", ["@anna", "@ben"]],
  ["@anna-lee and @anna.lee", ["@anna-lee", "@anna.lee"]],
  ["@anna@ben", ["@anna"]],
  ["`open @anna", ["@anna"]],
  ["mail anna@ben.nl", []],
  ["https://x.nl/@anna", []],
  ["@@anna", []],
  ["é@anna", []],
  ["@1anna", []],
  ["`@anna`", []],
  ["```\n@anna\n```", []],
  ["``a ` @anna`` @ben", ["@ben"]],
  ["@channel, @here and @everyone", ["@channel"]],
])("in %j the names are %j", (text, found) => expect(chips(text)).toEqual(found));

test("a name is a chip when the server says so", () => {
  expect(chips("@anna and @ben, @sanne and @gus", [2, 1, 6])).toEqual(["@anna", "@sanne", "@gus"]);
  expect(chips("@anna and @channel", [])).toEqual(["@channel"]);
  expect(html("@anna", [2])).toContain(`title="Anna"`);
  // While it is on its way: not somebody who has gone, and not yourself.
  expect(chips("@anna, @sanne and @gus")).toEqual(["@anna"]);
  expect(chips("@channel", [], { everyone: false })).toEqual([]);
  expect(chips("[@anna](https://a.example)", [2])).toEqual([]);
});

test("a name leads to who that is, beside the conversation", () => {
  const to = (text: string) => Array.from(html(text, [1, 2], { here: "/c/5" }).matchAll(/href="([^"]*)"[^>]*data-slot="mention"|data-slot="mention"[^>]*href="([^"]*)"/g), ([, a, b]) => a ?? b);
  expect(to("@anna and @sanne, not @channel or @ben")).toEqual(["/c/5/u/2", "/c/5/u/1"]);
});

test("Tab goes past the links of a message that has not the stop of its list", () => {
  const text = "@anna #general https://a.example", out = (stop: boolean) => renderToStaticMarkup(
    <MemoryRouter><Reach value={stop}><NamesContext value={{ ...names, here: "/c/5" }}><MessageText text={text} named={[2]} /></NamesContext></Reach></MemoryRouter>);
  expect(out(true)).not.toContain("tabindex");
  expect(out(false).match(/<a [^>]*tabindex="-1"/g)).toHaveLength(3);
});

test("the name of a channel that one may see is a link to it", () => {
  expect(links("see #general, (#Été-2025) and #2nd_floor-")).toEqual([["/c/1", "#general"], ["/c/7", "#Été-2025"], ["/c/8", "#2nd_floor-"]]);
  for (const text of ["#money", "a#general", "##general", "`#general`", "#general-2", "/#general", "&#general"]) expect(links(text), text).toEqual([]);
  expect(channelsIn("#General and #1 `#x` @anna")).toEqual(["general", "1", "x"]);
});
