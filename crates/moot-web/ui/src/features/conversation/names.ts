import { useMemo } from "react";
import type { Boot } from "@/api/events";
import type { Message } from "@/api/messages";
import { channelsIn, type Names } from "@/lib/mentions";
import { type Channel, useChannels } from "./channels";

/** Who and what the names in the messages of a channel lead to. The channels that you are not in are read when one of them seems to be named. */
export function useNames({ id, kind }: Channel, { me, users, channels: known }: Boot, messages: Message[]): Names {
  const people = useMemo(() => new Map(users.map((user) => [user.handle, user])), [users]);
  const named = useMemo(() => new Set(messages.flatMap(({ text }) => channelsIn(text))), [messages]);
  const { channels } = useChannels([...named].some((name) => !known.some((channel) => channel.name === name)));
  return { me: me.user.id, people, channels: new Map(channels.flatMap(({ id, name }) => (name === null ? [] : [[name, id]]))), everyone: kind !== "dm", here: `/c/${id}` };
}
