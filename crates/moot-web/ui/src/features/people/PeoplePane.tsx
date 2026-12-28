import { useParams } from "react-router";
import { useBoot } from "@/app/boot";
import { People } from "@/app/later";
import { RightPane } from "@/app/RightPane";
import { nameOf, useChannel } from "@/features/conversation/channels";

/** `/c/<channel>/people`: who is in it. */
export function PeoplePane() {
  const boot = useBoot(), { channel } = useChannel(useParams().channel);
  if (!channel) return null; // `Conversation` has said so
  return <RightPane title="People" of={nameOf(channel, boot)} to={`/c/${channel.id}`}><People channel={channel} /></RightPane>;
}
