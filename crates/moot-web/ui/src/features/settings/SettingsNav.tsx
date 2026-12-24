import { HOME } from "@/app/Page";
import { NavItem } from "@/components/ui/nav-item";

/** What the sidebar is in settings. On a phone the arrow in the header of the page is the way out. */
export const SettingsNav = () => (
  <nav aria-label="Settings" className="px-2 py-3">
    <NavItem icon="chevron-left" name={HOME.label} to={HOME.to} />
  </nav>
);
