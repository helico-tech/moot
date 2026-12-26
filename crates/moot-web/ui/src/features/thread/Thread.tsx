import { useRef } from "react";
import { useLocation, useNavigate, useParams } from "react-router";
import { useBoot } from "@/app/boot";
import { useLeave } from "@/app/Page";
import { RightPane } from "@/app/RightPane";
import { toast } from "@/components/ui/toast";
import { type Channel, useChannel } from "@/features/conversation/channels";
import { Composer } from "@/features/conversation/Composer";
import { Closed } from "@/features/conversation/Conversation";
import { idIn, Messages, type MessagesHandle } from "@/features/conversation/Messages";

/** `/c/<channel>/t/<root>`: a message and the replies to it. */
export function Thread() {
  const { channel: at, root } = useParams(), { channel } = useChannel(at), to = `/c/${channel?.id}`;
  if (!channel) return null; // `Conversation` has said so
  return (
    <RightPane title="Thread" of={`#${channel.name}`} to={to} link={`${to}?m=${root}`}>
      <Replies key={root} channel={channel} root={idIn(root) ?? 0} />
    </RightPane>
  );
}

function Replies({ channel, root }: { channel: Channel; root: number }) {
  const boot = useBoot(), to = `/c/${channel.id}`, leave = useLeave(to), navigate = useNavigate(), { search, state } = useLocation(), messages = useRef<MessagesHandle>(null);
  const onRoot = (now: number | undefined) => {
    if (now !== undefined) return navigate(`${to}/t/${now}${search}`, { replace: true, state });
    toast("That message is gone.");
    leave();
  };
  return (
    <>
      <Messages ref={messages} channel={channel} boot={boot} thread={root} onRoot={onRoot} />
      {channel.me && channel.archived_at === null ? <Composer channel={channel} boot={boot} thread={root} onEditLast={() => messages.current?.editLast() ?? false} /> : <Closed channel={channel} boot={boot} thread />}
    </>
  );
}
