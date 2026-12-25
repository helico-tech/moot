import { useLocation, useMatch, useNavigate } from "react-router";
import type { Schema } from "@/api/client";
import type { Start } from "@/app/boot";
import { ConnectionBar } from "@/app/ConnectionBar";
import type { Open } from "@/app/Shell";
import { useServer } from "@/app/server";
import { Avatar } from "@/components/ui/avatar";
import { Button, type ButtonProps } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { SearchButton } from "@/components/ui/input";
import { Menu, MenuItem, MenuLine, MenuNote } from "@/components/ui/menu";
import { NavItem, NavList } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Tooltip } from "@/components/ui/tooltip";
import { useChannelForm } from "@/features/channels/ChannelForm";
import logo from "@/components/logo.svg?inline";
import { channelIcon, listed } from "@/features/conversation/channels";
import { useInvite } from "@/features/invites/InvitePeople";
import { JUMP } from "@/features/palette/Palette";
import { Settings } from "@/features/settings/pages";
import { cn } from "@/lib/utils";
import { usePhone } from "@/lib/phone";
import { DirectMessages } from "./DirectMessages";

/** The mark and the workspace's name. */
function Workspace(props: ButtonProps) {
  const { name, isPending } = useServer();
  return (
    <Tooltip text={name} side="right" whenCut>
      {/* 4 px around the mark, one of them the border. The name then starts where the names of the rows below it do. */}
      <Button variant="ghost" aria-label={isPending ? "Loading" : undefined} aria-busy={isPending} className="max-w-full min-w-0 gap-2 pr-2 pl-[3px] font-semibold data-popup-open:bg-accent max-sm:pr-2 max-sm:pl-[3px]" {...props}>
        <img src={logo} alt="" className="size-6" />
        {isPending ? <Skeleton className="w-24" /> : <span className="truncate">{name}</span>}
        <Icon name="chevron-down" className="text-muted-foreground" />
      </Button>
    </Tooltip>
  );
}

type YouProps = ButtonProps & { user: Schema<"User">; faceOnly: boolean };

/** Your face, and beside it your name with your status below. */
function You({ user, faceOnly, className, ...props }: YouProps) {
  const { name, status } = user;
  return (
    <Tooltip text={status ? `${name}, ${status}` : name} side="right" whenCut>
      <Button
        variant="ghost" size="lg"
        // The face stands below the mark of the workspace.
        className={cn("data-popup-open:bg-accent", faceOnly ? "aspect-square px-0 max-sm:px-0" : "min-w-0 flex-1 justify-start gap-2 pr-2 pl-[3px]", className)}
        {...props}
      >
        <Avatar user={user} size={faceOnly ? 28 : 36} />
        {faceOnly ? <span className="sr-only">{name}</span> : (
          <span className="grid min-w-0 text-left">
            <span className="truncate">{name}</span>
            {status && <span className="truncate text-xs font-normal text-muted-foreground">{status}</span>}
          </span>
        )}
      </Button>
    </Tooltip>
  );
}

/** The left column; on a phone the home page. */
export function Sidebar({ start: { boot, failed, signOut }, open: show }: { start: Start; open: Open }) {
  const navigate = useNavigate(), { pathname } = useLocation(), { version } = useServer(), phone = usePhone();
  const { invite, dialog } = useInvite(), { ask: newChannel, dialog: channelDialog } = useChannelForm();
  const toChannels = () => navigate("/channels", { state: { from: pathname } });
  const toSettings = () => navigate("/settings", { state: { from: pathname } });
  const ahead = (open: boolean) => { if (open) Settings.fetch(); }; // it is there before the press on it
  const yours = boot && (
    <Menu align={phone ? "end" : "start"} onOpenChange={ahead} trigger={<You user={boot.me.user} faceOnly={phone} />}>
      <MenuItem icon="settings" onClick={toSettings}>Settings</MenuItem>
      <MenuItem icon="leave" onClick={signOut}>Sign out</MenuItem>
    </Menu>
  );
  const open = useMatch("/c/:channel/*")?.params.channel;
  return (
    <nav aria-label="Channels and direct messages" className="flex h-full flex-col">
      <div className="flex h-13 shrink-0 items-center justify-between gap-2 px-2">
        <Menu onOpenChange={ahead} trigger={<Workspace />}>
          {boot && <MenuItem icon="plus" onClick={invite}>Invite people</MenuItem>}
          {boot && <MenuItem icon="search" onClick={toChannels}>Browse channels</MenuItem>}
          <MenuItem icon="settings" onClick={toSettings}>Settings</MenuItem>
          <MenuItem icon="info" onClick={(event) => show("shortcuts", event)}>Keyboard shortcuts</MenuItem>
          {version && <><MenuLine /><MenuNote>{`moot ${version}`}</MenuNote></>}
        </Menu>
        {phone && yours}
      </div>
      {phone && <ConnectionBar />}
      <div className="shrink-0 px-2 max-sm:pt-2"><SearchButton label={JUMP} keys="Mod+K" onClick={(event) => show("palette", event)} /></div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-[max(8px,env(safe-area-inset-bottom))]">
        {boot ? (
          <NavList>
            {/* A group: its button is also on the page of all channels. */}
            <div role="group" aria-label="Channels" className="px-2">
              <SectionLabel action={<IconButton icon="plus" label="New channel" size="sm" onClick={newChannel} />}>Channels</SectionLabel>
              <ul>
                {listed(boot).map((channel) => (
                  <li key={channel.id}><NavItem name={channel.name ?? ""} icon={channelIcon(channel)} to={`/c/${channel.id}`} state={channel.me!.unread_count > 0 ? "unread" : "read"} count={channel.me!.mention_count} selected={open === String(channel.id)} /></li>
                ))}
                <li><NavItem icon="search" name="Browse channels" to="/channels" selected={pathname === "/channels"} /></li>
              </ul>
            </div>
            <DirectMessages boot={boot} open={open} onNew={(event) => show("message", event)} />
            <ul className="mt-2 px-2"><li><NavItem icon="plus" name="Invite people" onClick={invite} /></li></ul>
          </NavList>
        ) : !failed && (
          <Loading className="mt-2 px-4">
            {["w-1/2", "w-3/5", "w-4/5", "w-2/3", "w-1/2", "w-3/4", "w-3/5", "w-2/3"].map((width, i) => (
              <div key={i} className="flex h-7 items-center max-sm:h-11"><Skeleton className={width} /></div>
            ))}
          </Loading>
        )}
      </div>
      {!phone && !failed && (
        <div className="shrink-0 pb-[env(safe-area-inset-bottom)]">
          {/* A group: your messages have a button with your name too. */}
          <div role="group" aria-label="You" className="flex h-15 items-center gap-1 border-t px-2">
            {yours ? (
              <>{yours}<IconButton icon="settings" label="Settings" onClick={toSettings} /></>
            ) : <Loading className="flex items-center gap-2 pl-1"><Skeleton shape="circle" className="size-9" /><Skeleton className="w-24" /></Loading>}
          </div>
        </div>
      )}
      {dialog}
      {channelDialog}
    </nav>
  );
}
