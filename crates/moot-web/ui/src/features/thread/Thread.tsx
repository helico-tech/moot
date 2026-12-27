import { useQueryClient } from "@tanstack/react-query";
import { use, useRef } from "react";
import { useLocation, useNavigate, useParams } from "react-router";
import { drop, useUnsent } from "@/api/unsent";
import { moveFiles } from "@/api/uploads";
import { useBoot } from "@/app/boot";
import { useLeave } from "@/app/Page";
import { RightPane } from "@/app/RightPane";
import { toast } from "@/components/ui/toast";
import { type Channel, nameOf, takesText, useChannel } from "@/features/conversation/channels";
import { Composer, type ComposerHandle, draftKey } from "@/features/conversation/Composer";
import { Closed, Rescue } from "@/features/conversation/Conversation";
import { idIn, Messages, type MessagesHandle } from "@/features/conversation/Messages";
import { keep, kept } from "@/lib/kept";

/** `/c/<channel>/t/<root>`: a message and the replies to it. */
export function Thread() {
  const { channel: at, root } = useParams(), boot = useBoot(), { channel } = useChannel(at), to = `/c/${channel?.id}`;
  if (!channel) return null; // `Conversation` has said so
  return (
    <RightPane title="Thread" of={nameOf(channel, boot)} to={to} link={`${to}?m=${root}`}>
      <Replies key={root} channel={channel} root={idIn(root) ?? 0} />
    </RightPane>
  );
}

function Replies({ channel, root }: { channel: Channel; root: number }) {
  const boot = useBoot(), to = `/c/${channel.id}`, leave = useLeave(to), navigate = useNavigate(), { search, state } = useLocation(), messages = useRef<MessagesHandle>(null), composer = useRef<ComposerHandle>(null);
  const qc = useQueryClient(), rescue = use(Rescue), unsent = useUnsent(channel.id, boot.me.user.id, root).filter(({ failed }) => failed !== undefined);
  const onRoot = (now: number | undefined) => {
    if (now !== undefined) return navigate(`${to}/t/${now}${search}`, { replace: true, state });
    toast("That message is gone.");
    // Nobody comes here again: what was written here, sent or not, goes on in the channel. The server takes no answer to a message that is gone, so none of it arrives as well.
    const draft = draftKey(channel.id, root), texts = [...unsent.map(({ text }) => text), kept(draft)].filter(Boolean);
    drop(qc, unsent.map(({ nonce }) => nonce));
    keep(draft, "");
    if (texts.length > 0) rescue(texts.join("\n\n"));
    moveFiles(draft, draftKey(channel.id), unsent.flatMap(({ files }) => files));
    leave();
  };
  return (
    <>
      <Messages ref={messages} channel={channel} boot={boot} thread={root} onRoot={onRoot} onLost={(text) => composer.current?.take(text)} />
      {takesText(channel, boot) ? <Composer ref={composer} channel={channel} boot={boot} thread={root} onEditLast={() => messages.current?.editLast() ?? false} /> : <Closed channel={channel} boot={boot} thread />}
    </>
  );
}
