import { useQuery } from "@tanstack/react-query";
import { call } from "@/api/client";
import { MEMBERS } from "@/api/events";

/** Who is in a channel. */
export const useMembers = (channel: number, enabled = true) => useQuery({
  queryKey: [...MEMBERS, channel],
  // shortcut: the first 1000 people of a channel, get the next page when a team is larger than that
  queryFn: ({ signal }) => call("channel.list_members", { channel, limit: 1000 }, signal),
  enabled,
});
