import { useQueryClient } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router";
import { call } from "@/api/client";
import { BOOT, type Boot, putChannel } from "@/api/events";

/** Goes to the conversation with these people. The server makes it when there is none yet; one that is here needs no answer. */
export function useOpenDirect() {
  const qc = useQueryClient(), navigate = useNavigate(), { pathname } = useLocation();
  return async (users: number[]) => {
    const boot = qc.getQueryData<Boot>(BOOT), key = [...users, boot?.me.user.id ?? 0].sort((a, b) => a - b).join();
    const known = boot?.channels.find(({ member_ids, me }) => me && member_ids?.join() === key), channel = known ?? await call("dm.open", { users });
    if (!known) putChannel(qc, channel);
    navigate(`/c/${channel.id}`, { state: { from: pathname } });
  };
}
