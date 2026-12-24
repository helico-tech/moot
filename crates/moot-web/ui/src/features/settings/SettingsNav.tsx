import { NavItem } from "@/components/ui/nav-item";

/** The way out of settings: in the sidebar, and on a phone in the header. */
export const BACK = { label: "Back to chat", to: "/" };

/** What the sidebar is in settings. */
export const SettingsNav = () => (
  <nav aria-label="Settings" className="px-2 py-3">
    <NavItem icon="chevron-left" name={BACK.label} to={BACK.to} />
  </nav>
);
