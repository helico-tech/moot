import { useLocation, useNavigate } from "react-router";
import { useServer } from "@/app/server";
import { Button, type ButtonProps } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Menu, MenuItem, MenuLine, MenuNote } from "@/components/ui/menu";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip } from "@/components/ui/tooltip";

/** The mark and the workspace's name. */
function Workspace(props: ButtonProps) {
  const { name, isPending } = useServer();
  return (
    <Tooltip text={name} side="right" whenCut>
      {/* 4 px around the mark, one of them the border. The name then starts where the names of the rows below it do. */}
      <Button variant="ghost" aria-label={isPending ? "Loading" : undefined} aria-busy={isPending} className="max-w-full min-w-0 gap-2 pr-2 pl-[3px] font-semibold max-sm:pr-2 max-sm:pl-[3px]" {...props}>
        <img src="/favicon.svg" alt="" className="size-6" />
        {isPending ? <Skeleton className="w-24" /> : <span className="truncate">{name}</span>}
        <Icon name="chevron-down" className="text-muted-foreground" />
      </Button>
    </Tooltip>
  );
}

/** The left column; on a phone the home page. */
export function Sidebar() {
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const { version } = useServer();
  return (
    <nav aria-label="Channels and direct messages" className="px-2">
      <div className="flex h-13 items-center">
        <Menu trigger={<Workspace />}>
          <MenuItem icon="settings" onClick={() => navigate("/settings", { state: { from: pathname } })}>Settings</MenuItem>
          {version && <><MenuLine /><MenuNote>{`moot ${version}`}</MenuNote></>}
        </Menu>
      </div>
    </nav>
  );
}
