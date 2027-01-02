import type { ReactNode } from "react";
import { Avatar, AvatarGroup } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { CountPill } from "@/components/ui/count-pill";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { NavItem } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Tag } from "@/components/ui/tag";
import { Grid, Row, Section, Shown, STATES } from "./parts";
import { aiko, bot, broken, bram, lee, fleur, jeroen, sanne, omar, pictured, pictured2, priya, sam, daan } from "./people";

const nothing = () => {};

/** A piece of the sidebar: its width and its ground. */
const Sidebar = ({ children }: { children: ReactNode }) => <div className="w-64 rounded-lg bg-sidebar p-2 max-sm:w-full">{children}</div>;
/** The edge of a page or a card, around what stands in the middle of it. */
const Frame = ({ children }: { children: ReactNode }) => <div className="rounded-lg border">{children}</div>;

/** `/kit/lists`: what lists are made of, in every variant and state. */
export default function Lists() {
  return (
    <main className="mx-auto max-w-260 px-(--gutter) py-8 mt-[env(safe-area-inset-top)] mb-(--safe-bottom)">
      <h1 className="text-hero">Lists</h1>
      <p className="mt-1 text-muted-foreground">What lists are made of, in every variant and state.</p>

      <Section title="Avatar">
        <Row>
          {[sanne, daan, priya, bram, aiko, sam, fleur, omar].map((user) => <Shown key={user.id} state={user.name.split(" ")[0]!}><Avatar user={user} /></Shown>)}
        </Row>
        {([20, 28, 36, 48, 72] as const).map((size) => (
          <Row key={size}>
            <Shown state={`${size}`}><Avatar user={sanne} size={size} /></Shown>
            <Shown state="Picture"><Avatar user={pictured} size={size} /></Shown>
            <Shown state="Active"><Avatar user={pictured2} size={size} presence="active" /></Shown>
            <Shown state="Away"><Avatar user={bram} size={size} presence="away" /></Shown>
            <Shown state="Bot"><Avatar user={bot} size={size} /></Shown>
          </Row>
        ))}
        <Row>
          <Shown state="Picture gone"><Avatar user={broken} /></Shown>
          <Shown state="One word"><Avatar user={lee} /></Shown>
          <Shown state="Group of one"><AvatarGroup users={[daan]} /></Shown>
          <Shown state="Group, three at most"><AvatarGroup users={[pictured, priya, bot, daan]} /></Shown>
        </Row>
      </Section>

      <Section title="Tag and count pill">
        <Row>
          <li className="flex flex-wrap gap-2">{["Bot", "Admin", "Owner", "Private", "Archived", "Deactivated"].map((word) => <Tag key={word}>{word}</Tag>)}</li>
          <li className="flex gap-2">{[1, 9, 12, 99, 100].map((count) => <CountPill key={count} count={count} />)}</li>
        </Row>
      </Section>

      <Section title="Sidebar row">
        <ul className="flex flex-wrap gap-8">
          <li className="max-sm:w-full">
            <Sidebar>
              <SectionLabel action={<IconButton icon="plus" label="New channel" size="sm" />}>Channels</SectionLabel>
              <NavItem icon="hash" name="deploys" state="unread" to="/kit/lists" />
              <NavItem icon="hash" name="general" selected to="/kit/lists" />
              <NavItem icon="lock" name="money" to="/kit/lists" />
              <NavItem icon="hash" name="random" state="quiet" to="/kit/lists" />
              <NavItem icon="hash" name="website" count={3} to="/kit/lists" />
              <NavItem icon="hash" name="platform" unsent={1} to="/kit/lists" />
              <NavItem icon="hash" name="visitors" count={2} unsent={1} to="/kit/lists" />
              <NavItem icon="hash" name="customer-support-and-refund-requests-europe-2026" count={128} to="/kit/lists" />
              <NavItem icon="search" name="Browse channels" onClick={nothing} />
              <SectionLabel action={<IconButton icon="plus" label="New message" size="sm" />}>Direct messages</SectionLabel>
              <NavItem user={pictured2} presence="active" name="Daan Visser" count={1} to="/kit/lists" />
              <NavItem user={jeroen} presence="away" name="Jeroen van Oldenbarnevelt-Hoogendoorn" to="/kit/lists" />
              <NavItem user={bot} name="Deploys" to="/kit/lists" />
              <NavItem icon="plus" name="Invite people" onClick={nothing} />
            </Sidebar>
          </li>
          <li className="max-sm:w-full">
            <Sidebar>
              <SectionLabel>One of each, selected</SectionLabel>
              <NavItem icon="hash" name="read" selected to="/kit/lists" />
              <NavItem icon="hash" name="unread" state="unread" selected to="/kit/lists" />
              <NavItem icon="hash" name="for you" count={12} selected to="/kit/lists" />
              <NavItem icon="hash" name="quiet" state="quiet" selected to="/kit/lists" />
              <NavItem icon="hash" name="not sent" unsent={1} selected to="/kit/lists" />
              <NavItem user={bram} presence="away" name="Bram Jansen" selected to="/kit/lists" />
              <NavItem icon="plus" name="an action" selected to="/kit/lists" />
            </Sidebar>
          </li>
          <li className="max-sm:w-full">
            <Sidebar>
              <SectionLabel>States</SectionLabel>
              <ul className="grid gap-3">{STATES.map(([state, look]) => <Shown key={state} state={state} look={look}><NavItem icon="hash" name="design" onClick={nothing} /></Shown>)}</ul>
            </Sidebar>
          </li>
        </ul>
      </Section>

      <Section title="List row">
        <div className="grid grid-cols-1 gap-x-8 gap-y-6 lg:grid-cols-2">
          <ul>
            <ListRow start={<Avatar user={pictured} presence="active" />} title="Sanne de Vries" tags={<Tag>Owner</Tag>} text="@sanne" onClick={nothing} />
            <ListRow
              start={<Avatar user={pictured2} presence="active" />} title="Daan Visser" tags={<Tag>Admin</Tag>} text="@daan" onClick={nothing}
              actions={<IconButton icon="more" label="More about Daan Visser" />}
            />
            <ListRow
              start={<Avatar user={jeroen} presence="away" />} title="Jeroen van Oldenbarnevelt-Hoogendoorn" text="@jeroen-van-oldenbarnevelt" onClick={nothing}
              actions={<Button size="sm">Message</Button>}
            />
            <ListRow start={<Avatar user={bot} />} title="Deploys" tags={<Tag>Bot</Tag>} text="@deploys-bot" />
          </ul>
          <ul>
            <ListRow start={<Icon name="hash" />} title="general" onClick={nothing} />
            <ListRow start={<Icon name="lock" />} title="money" tags={<Tag>Private</Tag>} onClick={nothing} />
            <ListRow start={<Icon name="hash" />} title="design" actions={<Button size="sm">Join</Button>} />
            <ListRow title="Workspace" text="Stroopwafel Software" onClick={nothing} onward />
            <ListRow title="Canal Rowing Club" text="/canal-rowing" href="#canal-rowing" news={{ unread: true, count: 2 }} onward />
            <ListRow title="Stroopwafel Software" text="/stroopwafel" href="#stroopwafel" news={{ unread: false, count: 0 }} onward />
            <ListRow title="Firefox on Linux" text="Last used 2 March" actions={<Button size="sm">Sign out</Button>} />
            <ListRow title="status.stroopwafel.example" wrong="Stopped, because Daan Visser is no longer an admin. Make a new one." actions={<Button size="sm">Delete</Button>} />
            <ListRow title="Safari on iPhone" tags={<Tag>This device</Tag>} text="Active now" />
          </ul>
        </div>
        <ul className="mt-6 grid grid-cols-1 gap-x-8 gap-y-6 sm:grid-cols-2 lg:grid-cols-4">
          {STATES.map(([state, look]) => (
            <Shown key={state} state={state} look={look}><ul><ListRow start={<Avatar user={priya} />} title="Priya Nair" text="@priya" onClick={nothing} /></ul></Shown>
          ))}
        </ul>
      </Section>

      <Section title="Card">
        <ul className="grid grid-cols-1 gap-x-8 gap-y-4 lg:grid-cols-2">
          <Card start={<Avatar user={bot} />} title="Deploys" tags={<Tag>Bot</Tag>} text="@deploys-bot">
            <ul className="px-2"><ListRow title="deploy script" text="Last used today" actions={<Button size="sm">Revoke</Button>} /></ul>
          </Card>
          <Card start={<Avatar user={jeroen} />} title="Jeroen van Oldenbarnevelt-Hoogendoorn" text="@jeroen-van-oldenbarnevelt"><p className="px-4 py-3 text-muted-foreground">Nothing here yet</p></Card>
        </ul>
      </Section>

      <Section title="Skeleton">
        <Grid>
          <Shown state="Line"><Loading><Skeleton className="w-40" /></Loading></Shown>
          <Shown state="Circle"><Loading><Skeleton shape="circle" className="size-9" /></Loading></Shown>
          <Shown state="Block"><Loading><Skeleton shape="block" className="h-8 w-40" /></Loading></Shown>
          <Shown state="In the sidebar"><Loading>{["w-1/2", "w-4/5", "w-3/5"].map((width) => <span key={width} className="flex h-7 items-center px-2 max-sm:h-11"><Skeleton className={width} /></span>)}</Loading></Shown>
          <Shown state="In a list of people">
            <ListSkeleton rows={2} start="face" />
          </Shown>
          <Shown state="In a form"><Loading className="grid gap-2"><Skeleton className="w-20" /><Skeleton shape="block" className="h-8 w-full max-sm:h-11" /></Loading></Shown>
        </Grid>
      </Section>

      <Section title="Empty state">
        <ul className="grid grid-cols-1 gap-x-8 gap-y-6 lg:grid-cols-2">
          <Shown state="A page">
            <Frame><EmptyState icon="warning" title="Can’t load your messages" text="moot didn’t answer. Check your connection and try again." action={<Button>Try again</Button>} /></Frame>
          </Shown>
          <Shown state="A page, with one primary button">
            <Frame><EmptyState icon="bot" title="No bots yet" text="A bot is an account for a program. It posts with a token." action={<Button variant="primary" icon="plus">New bot</Button>} /></Frame>
          </Shown>
          <Shown state="Inline"><Frame><EmptyState inline icon="search" title="No channel matches “zzz”" action={<Button icon="plus">New channel</Button>} /></Frame></Shown>
          <Shown state="Inline, with a sentence"><Frame><EmptyState inline icon="link" title="No open invites" text="Create a link and send it to someone." /></Frame></Shown>
        </ul>
      </Section>
    </main>
  );
}
