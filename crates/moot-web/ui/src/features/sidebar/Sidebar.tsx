import { useLocation, useMatch, useNavigate } from "react-router";
import type { Schema } from "@/api/client";
import { hasNews, openOf, SERVER_WARNING } from "@/app/account";
import type { Start } from "@/app/boot";
import { CantBoot } from "@/app/CantBoot";
import { ConnectionBar } from "@/app/ConnectionBar";
import type { Make, Open } from "@/app/Shell";
import { Avatar } from "@/components/ui/avatar";
import { Button, type ButtonProps } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { SearchButton } from "@/components/ui/input";
import { Menu, MenuGroup, MenuItem, MenuLine, MenuLink, MenuNote } from "@/components/ui/menu";
import { NavItem, NavList } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Spinner } from "@/components/ui/spinner";
import { Tooltip } from "@/components/ui/tooltip";
import logo from "@/components/logo.svg?inline";
import { conversations, forYou, listed, stateOf } from "@/features/conversation/channels";
import { JUMP } from "@/features/palette/Palette";
import { fetchSettings, PROFILE } from "@/features/settings/pages";
import { cn } from "@/lib/utils";
import { onTouch, usePhone } from "@/lib/phone";
import { DirectMessages } from "./DirectMessages";
import { TalkItem } from "./TalkItem";

/** A skeleton here: its own grey can hardly be seen on that of the sidebar. */
const ON_SIDE = "bg-pressed";
/** The same for the ground of a button whose menu is open. */
const OPEN = "data-popup-open:bg-pressed";

/** The mark and the workspace's name. Without a name: the server has not said it yet. `news`: another workspace has something new. */
function Workspace({ name, news, warning, waits, className, ...props }: ButtonProps & { name: string | undefined; news: boolean; warning?: string; /** What was picked in its menu is on its way. */ waits: boolean }) {
  const label = name === undefined ? "Loading" : news ? `${name}, something new in another workspace` : undefined;
  return (
    <Tooltip text={name ?? ""} side="right" whenCut>
      {/* 4 px around the mark, one of them the border. The name then starts where the names of the rows below it do. */}
      <Button variant="ghost" aria-label={label} aria-description={warning} aria-busy={waits || name === undefined} className={cn("max-w-full min-w-0 gap-2 pr-2 pl-[3px] font-semibold max-sm:pr-2 max-sm:pl-[3px]", className, OPEN)} {...props}>
        <img src={logo} alt="" className="size-6" />
        {name === undefined ? <Skeleton className={cn("w-24", ON_SIDE)} /> : <span className="truncate">{name}</span>}
        {waits ? <Spinner className="mx-px" /> : <Icon name="chevron-down" className="text-muted-foreground" />}
        {warning && <Icon name="warning" className="text-destructive" />}
        {news && <span className="ml-1 size-2 shrink-0 rounded-full border-4 border-brand" />}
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
        className={cn(faceOnly ? "-mr-1 aspect-square rounded-full px-0 max-sm:px-0" : "min-w-0 flex-1 justify-start gap-2 pr-2 pl-[3px]", className, OPEN)}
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
export function Sidebar({ start: { boot, failed, mine, askMine, again, signOut }, open: show, invite, newChannel, newMessage, newWorkspace, waits }: { start: Start; open: Open } & Make) {
  const navigate = useNavigate(), { pathname } = useLocation(), phone = usePhone();
  const toChannels = () => navigate("/channels", { state: { from: pathname } });
  const toSettings = () => navigate("/settings", { state: { from: pathname } });
  const toStatus = () => navigate(PROFILE.to, { state: { from: pathname, focus: "status" } });
  const ahead = (open: boolean) => { if (open) fetchSettings(); }; // it is there before the press on it
  const warning = mine?.account.server_admin && mine.server_wrong ? SERVER_WARNING : undefined;
  const yours = boot && (
    <Menu align={phone ? "end" : "start"} onOpenChange={ahead} trigger={<You user={boot.me.user} faceOnly={phone} />}>
      <MenuItem icon="edit" onClick={toStatus}>{boot.me.user.status || "Set a status"}</MenuItem>
      <MenuItem icon="settings" onClick={toSettings}>Settings</MenuItem>
      <MenuItem icon="leave" onClick={signOut}>Sign out</MenuItem>
    </Menu>
  );
  // Of this one the page itself knows more, and at once.
  const all = boot && mine ? openOf(mine).map((one) => one.id === boot.workspace.id ? { ...one, name: boot.workspace.name, unread: conversations(boot).some((channel) => stateOf(channel, boot) === "unread"), mention_count: forYou(boot) } : one) : [];
  const open = useMatch("/c/:channel/*")?.params.channel;
  return (
    <nav aria-label="Channels and direct messages" className="flex h-full flex-col">
      <div className="flex h-13 shrink-0 items-center justify-between gap-2 px-2">
        <Menu onOpenChange={(opens) => { ahead(opens); if (opens && boot) askMine(); }} trigger={<Workspace warning={warning} name={boot?.workspace.name ?? (failed ? "moot" : undefined)} news={all.some((one) => one.id !== boot?.workspace.id && hasNews(one))} waits={waits === "newWorkspace"} />}>
          {all.length > 1 && (
            <>
              <MenuGroup label="Workspaces">
                {all.map((one) => <MenuLink key={one.id} href={`/${one.address}`} current={one.id === boot?.workspace.id} unread={hasNews(one)} count={one.mention_count}>{one.name}</MenuLink>)}
              </MenuGroup>
              <MenuLine />
            </>
          )}
          {boot && <MenuItem icon="plus" onClick={invite}>Invite people</MenuItem>}
          {boot && <MenuItem icon="search" onClick={toChannels}>Browse channels</MenuItem>}
          <MenuItem icon="settings" onClick={toSettings}>Settings</MenuItem>
          {!onTouch() && <MenuItem icon="keyboard" onClick={(event) => show("shortcuts", event)}>Keyboard shortcuts</MenuItem>}
          {mine?.account.server_admin && <><MenuLine /><MenuItem icon="plus" onClick={newWorkspace}>New workspace</MenuItem><MenuLink icon="settings" href="/server" warning={warning}>Server settings</MenuLink></>}
          {boot && <><MenuLine /><MenuNote>{`moot ${boot.version}`}</MenuNote></>}
        </Menu>
        {phone && (yours || (!failed && <Skeleton shape="circle" className={cn("mr-1 size-7", ON_SIDE)} />))}
      </div>
      {phone && <ConnectionBar />}
      <div className="shrink-0 px-2 max-sm:pt-2"><SearchButton label={JUMP} keys="Mod+K" onClick={(event) => show("palette", event)} /></div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-[max(8px,var(--safe-bottom))]">
        {boot ? (
          <NavList>
            {/* A group: its button is also on the page of all channels. */}
            <div role="group" aria-label="Channels" className="px-2">
              <SectionLabel action={<IconButton icon="plus" label="New channel" size="sm" loading={waits === "newChannel"} onClick={newChannel} />}>Channels</SectionLabel>
              <ul>
                {listed(boot).map((channel) => (
                  <li key={channel.id}><TalkItem channel={channel} boot={boot} open={open} /></li>
                ))}
                <li className="mt-2"><NavItem icon="search" name="Browse channels" to="/channels" selected={pathname === "/channels"} /></li>
              </ul>
            </div>
            <DirectMessages boot={boot} open={open} waits={waits === "newMessage"} onNew={newMessage} />
            <ul className="mt-2 px-2"><li><NavItem icon="plus" name="Invite people" loading={waits === "invite"} onClick={invite} /></li></ul>
          </NavList>
        ) : failed ? phone && <CantBoot why={failed} again={again} /> : (
          // The label, and then the rows with their icons.
          <Loading className="px-4 pt-2 *:flex *:h-7 *:items-center *:gap-2.5 max-sm:*:h-11 max-sm:*:gap-2">
            <div><Skeleton className={cn("w-16", ON_SIDE)} /></div>
            {["w-3/5", "w-4/5", "w-2/3", "w-1/2", "w-3/4", "w-3/5", "w-2/3"].map((width, i) => (
              <div key={i}><Skeleton shape="block" className={cn("ml-0.5 size-4 max-sm:ml-0 max-sm:size-5", ON_SIDE)} /><Skeleton className={cn(width, ON_SIDE)} /></div>
            ))}
          </Loading>
        )}
      </div>
      {!phone && (
        <div className="shrink-0 pb-(--safe-bottom)">
          {/* A group: your messages have a button with your name too. */}
          <div role="group" aria-label="You" className={cn("flex h-15 items-center gap-1 px-2", !failed && "border-t")}>
            {yours ? (
              <>{yours}<IconButton icon="settings" label="Settings" onClick={toSettings} /></>
            ) : !failed && <Loading className="flex items-center gap-2 pl-1"><Skeleton shape="circle" className={cn("size-9", ON_SIDE)} /><Skeleton className={cn("w-24", ON_SIDE)} /></Loading>}
          </div>
        </div>
      )}
    </nav>
  );
}
