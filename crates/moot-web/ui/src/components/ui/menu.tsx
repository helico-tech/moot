import { Menu as Base } from "@base-ui/react/menu";
import { type ReactElement, type ReactNode, use, useEffect, useId, useRef } from "react";
import { cn } from "@/lib/utils";
import { News } from "./count-pill";
import { Icon, type IconName } from "./icon";
import { card, Grab, item, Layer, scrim, Step, useLeaves } from "./layer";
import type { Option } from "./select";

type Props = Omit<Base.Root.Props, "children"> & {
  /** The button that opens it. */
  trigger: ReactElement;
  /** The edge of the button that it lines up with. */
  align?: "start" | "end";
  /** So much further in, in px. Below 0: over the edge of the button, to that of the frame around it. */
  inset?: number;
  /** What has the focus when it closes, for a menu whose button is gone by then: an element, `true` for the button, `false` for nothing. */
  back?: (how: string) => HTMLElement | null | boolean;
  children: ReactNode;
};

/** Actions behind a button, or a choice. On a phone a sheet. Going to another page closes it. */
export function Menu({ trigger, align = "start", inset, back, children, ...props }: Props) {
  const popup = useRef<HTMLDivElement>(null), actions = useRef<Base.Root.Actions>(null), left = useLeaves(popup, () => actions.current?.close());
  return (
    <Base.Root actionsRef={actions} {...props}>
      {/* Drawn as under the mouse while it is open. */}
      <Base.Trigger render={trigger} className="data-popup-open:bg-accent" />
      <Base.Portal container={use(Layer)}>
        <Base.Backdrop className={cn(scrim, "z-60 sm:hidden")} />
        <Base.Positioner align={align} alignOffset={inset} sideOffset={4} className="z-60 max-sm:sheet-place!">
          <Base.Popup ref={popup} finalFocus={back && ((how) => left(back(how)))} data-slot="menu" className={cn(card, "max-w-80 min-w-50 p-1 max-sm:sheet max-sm:pt-0")}>
            <Step />
            <Grab />
            {children}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}

type ItemProps = Omit<Base.Item.Props, "className" | "children"> & {
  icon?: IconName;
  /** It deletes: red, and the last one, after a `MenuLine`. */
  danger?: boolean;
  children: string;
};

export function MenuItem({ icon, danger = false, children, ...props }: ItemProps) {
  return (
    <Base.Item className={cn(item, danger && "text-destructive")} {...props}>
      {icon && <Icon name={icon} className={cn("max-sm:size-5", !danger && "text-muted-foreground")} />}
      <span title={children} className="truncate">{children}</span>
    </Base.Item>
  );
}

type LinkProps = {
  href: string;
  /** Without one it stands where the others have it: a tick for the one that one is at, or nothing. */
  icon?: IconName;
  current?: boolean;
  unread?: boolean;
  /** Messages for you there. */
  count?: number;
  children: string;
};

/** A row that leads to a page which the browser loads, such as another workspace. */
export function MenuLink({ href, icon, current = false, unread = false, count = 0, children }: LinkProps) {
  const shown = icon ?? (current ? "check" : undefined);
  return (
    <Base.LinkItem href={href} label={children} closeOnClick aria-current={current || undefined} className={cn(item, unread && "font-semibold")}>
      <span className="grid size-4 shrink-0 place-items-center max-sm:size-5">{shown && <Icon name={shown} className={cn("max-sm:size-5", icon && "text-muted-foreground")} />}</span>
      <News name={children} unread={unread} count={count} />
    </Base.LinkItem>
  );
}

/** Some rows that belong together, with a name for who hears them. */
export const MenuGroup = ({ label, children }: { label: string; children: ReactNode }) => <Base.Group aria-label={label}>{children}</Base.Group>;

export const MenuLine = () => <Base.Separator className="-mx-1 my-1 h-px bg-border forced-colors:bg-[CanvasText]" />;

/** What a sheet is about, at its top: a name, and a text that has no room on the page. */
export const MenuTitle = ({ title, text }: { title: string; text?: ReactNode }) => (
  <div className="grid grid-cols-1 gap-1 px-3 pb-3">
    <p className="text-title wrap-anywhere">{title}</p>
    {text && <p className="text-sm wrap-anywhere text-muted-foreground">{text}</p>}
  </div>
);

/** Words in a menu that nobody can press, such as the version. */
export const MenuNote = ({ children }: { children: string }) => <div className="px-2 py-1 text-xs text-faint max-sm:px-3 max-sm:py-2">{children}</div>;

/** A row of emoji at the top of a sheet, each for one press. */
export const MenuFaces = ({ label, children }: { label: string; children: ReactNode }) => <div role="group" aria-label={label} className="mx-1 mb-2 flex justify-between">{children}</div>;

type FaceProps = Omit<Base.Item.Props, "className" | "children"> & { label: string; /** It is chosen already. */ on?: boolean; children: ReactNode };
export const MenuFace = ({ label, on = false, children, ...props }: FaceProps) => (
  <Base.Item
    aria-label={label}
    className={cn("grid size-11 shrink-0 place-items-center rounded-full border border-transparent text-hero select-none focus-visible:outline-offset-0 data-highlighted:bg-accent", on && "border-brand bg-brand-soft")}
    {...props}
  >
    {children}
  </Base.Item>
);

type RadioProps<T extends string> = { label: string; /** What picking one does, when the options do not say it. */ hint?: string; options: Option<T>[]; value: T; onValueChange: (value: T) => void };

/** One of a few, with a tick at the one that holds. A press picks it and closes the menu. */
export function MenuRadio<T extends string>({ label, hint, options, value, onValueChange }: RadioProps<T>) {
  const group = useRef<HTMLDivElement>(null), about = useId();
  // It starts at the one that holds, as a select does. Base UI has no word for that, and takes the first a moment after it opens.
  useEffect(() => {
    const frame = requestAnimationFrame(() => group.current?.querySelector<HTMLElement>("[aria-checked=true]")?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <Base.RadioGroup ref={group} aria-describedby={hint && about} value={value} onValueChange={(next: T) => onValueChange(next)}>
      <Base.Group>
        <Base.GroupLabel className="px-2 py-1 text-xs font-medium text-faint max-sm:px-3">{label}</Base.GroupLabel>
        {options.map((option) => (
          <Base.RadioItem key={option.value} value={option.value} disabled={option.disabled} closeOnClick className={item}>
            <span title={option.label} className="flex-1 truncate">{option.label}</span>
            <Base.RadioItemIndicator><Icon name="check" className="max-sm:size-5" /></Base.RadioItemIndicator>
          </Base.RadioItem>
        ))}
        {hint && <p id={about} className="max-w-60 px-2 py-1 text-xs text-pretty text-muted-foreground max-sm:max-w-full max-sm:px-3 max-sm:py-2">{hint}</p>}
      </Base.Group>
    </Base.RadioGroup>
  );
}
