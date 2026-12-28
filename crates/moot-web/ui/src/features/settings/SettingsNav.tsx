import { useLocation } from "react-router";
import type { Boot } from "@/api/events";
import { isAdmin } from "@/app/boot";
import { HOME } from "@/app/Page";
import { NavItem } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { ACCOUNT, ACTIONS, BOTS, INVITES, NOTIFICATIONS, PEOPLE, PROFILE, TOKENS, WEBHOOKS, WORKSPACE } from "./pages";

/** What the sidebar is in settings. A phone has no room for it: there `/settings` leads to the other pages, and the arrow in the header out. */
export function SettingsNav({ boot }: { boot: Boot | undefined }) {
  const { pathname } = useLocation();
  const page = ({ name, to }: typeof PROFILE) => <NavItem name={name} to={to} selected={pathname === to} />;
  return (
    <nav aria-label="Settings" className="h-full overflow-y-auto px-2 py-3">
      <NavItem icon="chevron-left" name={HOME.label} to={HOME.to} />
      <SectionLabel>You</SectionLabel>
      {page(PROFILE)}
      {page(ACCOUNT)}
      {page(NOTIFICATIONS)}
      {boot && <>{page(TOKENS)}<SectionLabel>Workspace</SectionLabel>{page(PEOPLE)}{page(INVITES)}{isAdmin(boot) && <>{page(BOTS)}{page(WEBHOOKS)}{page(ACTIONS)}{page(WORKSPACE)}</>}</>}
    </nav>
  );
}
