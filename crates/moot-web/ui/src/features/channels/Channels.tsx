import { ChannelList, useChannelForm } from "@/app/later";
import { HOME, Page } from "@/app/Page";
import { Button } from "@/components/ui/button";
import { ListSkeleton } from "@/components/ui/list-row";
import { Skeleton } from "@/components/ui/skeleton";
import { Content } from "@/features/settings/Content";

const loading = <Content><ListSkeleton rows={4} start="icon" className="-mx-2"><Skeleton shape="block" className="mx-2 mb-3 h-8 max-sm:mb-13 max-sm:h-11" /></ListSkeleton></Content>;

/** `/channels`. */
export function Channels() {
  const { ask, dialog, waits } = useChannelForm({});
  return (
    <Page title="Channels" back={HOME} action={<Button variant="primary" icon="plus" loading={waits} onClick={ask}>New channel</Button>} loading={loading}>
      <ChannelList />
      {dialog}
    </Page>
  );
}
