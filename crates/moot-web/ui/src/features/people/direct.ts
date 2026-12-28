import { useQueryClient } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router";
import { call } from "@/api/client";
import { BOOT, type Boot, putChannel } from "@/api/events";
import { within } from "@/lib/address";
import { useStill } from "@/lib/still";

/**
 * Finds the conversation with these people, and gives the way to it. The server makes it when there is none yet; one that is
 * here needs no answer. What asks stays in front until then, and there is no way any more once it is not `asking`, or gone.
 * The way says whether another page comes, which closes what lies over this one.
 */
export function useOpenDirect(asking = true) {
  const qc = useQueryClient(), navigate = useNavigate(), { pathname } = useLocation(), waits = useStill(asking);
  return async (users: number[]) => {
    const boot = qc.getQueryData<Boot>(BOOT), key = [...new Set([...users, boot?.me.user.id ?? 0])].sort((a, b) => a - b).join(), still = waits();
    let channel = boot?.channels.find(({ member_ids, me }) => me && member_ids?.join() === key);
    if (!channel) {
      try { channel = await call("dm.open", { users }); } catch (error) {
        if (!still()) return;
        throw error;
      }
      putChannel(qc, channel);
    }
    if (!still()) return;
    const to = `/c/${channel.id}`;
    return () => {
      const comes = within(location.pathname) !== to;
      navigate(to, { state: { from: pathname } });
      return comes;
    };
  };
}
