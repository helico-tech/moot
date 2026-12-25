import { useEffect } from "react";
import { Navigate, useNavigate, useParams } from "react-router";
import { useBoot } from "@/app/boot";
import { Page } from "@/app/Page";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { channelIcon, setLast } from "./channels";

const BACK = { label: "Back to your conversations", to: "/" };

/** `/c/<channel>`: the id, or the name, which gives way to the id. */
export function Conversation() {
  const { channel: at } = useParams(), { channels } = useBoot();
  const channel = channels.find(({ id }) => String(id) === at) ?? channels.find(({ name }) => name === at), id = channel?.id;
  useEffect(() => { if (id !== undefined) setLast(id); }, [id]);

  if (!channel) return <Nothing />;
  if (String(channel.id) !== at) return <Navigate to={`/c/${channel.id}`} replace />;
  const { name, topic } = channel, icon = channelIcon(channel);
  return (
    <Page
      title={`#${name}`}
      back={BACK}
      header={
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Icon name={icon} className="text-muted-foreground max-sm:size-5" />
          <h1 title={name ?? undefined} className="truncate text-title">{name}</h1>
          {topic && <p title={topic} className="ml-1 min-w-12 flex-1 truncate text-xs text-muted-foreground max-sm:hidden">{topic}</p>}
        </div>
      }
    >
      <div className="flex min-h-full flex-col justify-end px-(--gutter) py-4">
        <span className="grid size-12 place-items-center rounded-full bg-accent text-muted-foreground"><Icon name={icon} size={24} /></span>
        <h2 className="mt-3 text-hero wrap-anywhere">#{name}</h2>
        <p className="mt-1 max-w-170 text-base wrap-anywhere">This is the start of #{name}.</p>
        {topic && <p className="mt-1 max-w-170 text-sm wrap-anywhere text-muted-foreground">{topic}</p>}
      </div>
    </Page>
  );
}

/** One text for what does not exist and for what is not yours: nobody learns which it is. */
function Nothing() {
  const navigate = useNavigate(), title = "There’s nothing here for you";
  return (
    <Page title={title}>
      <EmptyState as="h1" icon="comment" title={title} text="This conversation doesn’t exist, or you’re not in it." action={<Button onClick={() => navigate("/")}>Go to your messages</Button>} />
    </Page>
  );
}
