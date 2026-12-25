import { useLocation, useMatch, useNavigate } from "react-router";
import type { Boot } from "@/api/events";
import { useServer } from "@/app/server";
import { Button, type ButtonProps } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Menu, MenuItem, MenuLine, MenuNote } from "@/components/ui/menu";
import { NavItem } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Tooltip } from "@/components/ui/tooltip";
import { channelIcon, listed } from "@/features/conversation/channels";

/** The mark and the workspace's name. */
function Workspace(props: ButtonProps) {
  const { name, isPending } = useServer();
  return (
    <Tooltip text={name} side="right" whenCut>
      {/* 4 px around the mark, one of them the border. The name then starts where the names of the rows below it do. */}
      <Button variant="ghost" aria-label={isPending ? "Loading" : undefined} aria-busy={isPending} className="max-w-full min-w-0 gap-2 pr-2 pl-[3px] font-semibold data-popup-open:bg-accent max-sm:pr-2 max-sm:pl-[3px]" {...props}>
        <img src="/favicon.svg" alt="" className="size-6" />
        {isPending ? <Skeleton className="w-24" /> : <span className="truncate">{name}</span>}
        <Icon name="chevron-down" className="text-muted-foreground" />
      </Button>
    </Tooltip>
  );
}

type Props = {
  /** Without it the rows are on their way, or they did not come. */
  boot: Boot | undefined;
  failed: boolean;
};

/** The left column; on a phone the home page. */
export function Sidebar({ boot, failed }: Props) {
  const navigate = useNavigate(), { pathname } = useLocation(), { version } = useServer();
  const open = useMatch("/c/:channel/*")?.params.channel;
  return (
    <nav aria-label="Channels and direct messages" className="flex h-full flex-col">
      <div className="flex h-13 shrink-0 items-center px-2">
        <Menu trigger={<Workspace />}>
          <MenuItem icon="settings" onClick={() => navigate("/settings", { state: { from: pathname } })}>Settings</MenuItem>
          {version && <><MenuLine /><MenuNote>{`moot ${version}`}</MenuNote></>}
        </Menu>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-[max(8px,env(safe-area-inset-bottom))]">
        {boot ? (
          <>
            <SectionLabel>Channels</SectionLabel>
            {listed(boot).map((channel) => (
              <NavItem key={channel.id} name={channel.name ?? ""} icon={channelIcon(channel)} to={`/c/${channel.id}`} selected={open === String(channel.id)} />
            ))}
          </>
        ) : !failed && (
          <Loading className="mt-2 px-2">
            {["w-1/2", "w-3/5", "w-4/5", "w-2/3", "w-1/2", "w-3/4", "w-3/5", "w-2/3"].map((width, i) => (
              <div key={i} className="flex h-7 items-center max-sm:h-11"><Skeleton className={width} /></div>
            ))}
          </Loading>
        )}
      </div>
    </nav>
  );
}
