import { Combobox as Base } from "@base-ui/react/combobox";
import { use, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useFinder } from "@/lib/find";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { Avatar, type Face } from "./avatar";
import { SayError } from "./field";
import { Icon, type IconName } from "./icon";
import { card, Found, found, InDialog, Layer } from "./layer";
import { Tag } from "./tag";

/** A person or a channel. */
export type Choice = {
  id: number;
  name: string;
  /** Beside the name, and found too: a handle. */
  note?: string;
  /** Its face, or an icon. */
  user?: Face;
  icon?: IconName;
};

type Props = {
  options: Choice[];
  placeholder?: string;
  /** What the list says when nobody matches what was typed. */
  empty: (typed: string) => string;
  disabled?: boolean;
  "aria-label"?: string;
  className?: string;
} & (
  | { many?: false; value: number | null; onValueChange: (value: number | null) => void }
  /** Several: each is a chip in the field, and leaves the list. */
  | { many: true; value: number[]; onValueChange: (value: number[]) => void }
);

const Start = ({ user, icon }: Choice) => (user ? <Avatar user={user} size={20} /> : icon ? <Icon name={icon} className="mx-0.5 text-muted-foreground max-sm:mx-0 max-sm:size-5" /> : null);

/** One or more people or channels, found by typing. The first match is ready for Enter. Text that nobody was picked for stays, and is never sent as if it were not there. */
export function Combobox({ options, placeholder, empty, disabled, className, "aria-label": name, ...props }: Props) {
  const { contains, startsWith } = useFinder();
  const byId = (one: number | null) => options.find(({ id }) => id === one);
  // In the order they were chosen, so that Backspace takes out the last one.
  const chosen = props.many ? props.value.flatMap((id) => byId(id) ?? []) : (byId(props.value) ?? null);
  /** What stands in the field when nobody types: the one that is chosen. */
  const shown = Array.isArray(chosen) ? "" : (chosen?.name ?? "");
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState(shown);
  // Base UI keeps the first one ready for Enter when the text is erased, and lets go only of a list with nobody in it. So it has nobody for a moment that is never drawn.
  const [cleared, setCleared] = useState(false);
  useLayoutEffect(() => { if (cleared) setCleared(false); }, [cleared]);
  const wanted = typed === shown ? "" : typed.trim();
  // What was typed and not picked stays, whatever closes the list. Base UI would put back what stood there before.
  const field = useRef<HTMLInputElement>(null), before = useRef<string>(null);
  const write = (text: string, details: Base.Root.ChangeEventDetails) => {
    if (details.reason === "input-change") before.current = shown;
    else if (details.reason === "escape-key" || text === before.current) return details.cancel();
    setTyped(text);
    setCleared(!text.trim() && !!typed.trim());
  };
  /** Picks the one that is highlighted, if there is one. */
  const take = () => {
    const ready = document.getElementById(field.current?.getAttribute("aria-activedescendant") ?? "");
    ready?.click();
    return !!ready;
  };
  // And the form does not go without it. It takes the highlighted one along. Nobody is picked who is not in sight: then the list opens first.
  const left = typed.trim() !== shown, sayError = use(SayError);
  const hold = useEffectEvent((event: Event) => {
    if (flushSync(take)) return; // drawn at once: the form sends what was picked
    const some = items.some((choice) => has(choice, wanted));
    setOpen(some);
    // shortcut: with nobody chosen the form goes on, and says itself what is wrong; one that may go without anybody would drop the text, and needs a prop here
    if (!some && (Array.isArray(chosen) ? chosen.length === 0 : !chosen)) return;
    event.preventDefault();
    event.stopPropagation();
    field.current?.focus();
    if (!some) sayError(empty(typed));
  });
  /** A press on the button that sends the form. It is not one beside the list, which stays open for it. */
  const sends = ({ target }: Event) => target instanceof Element && !!field.current?.form?.contains(target.closest("[type=submit]"));
  useEffect(() => {
    const form = field.current?.form;
    if (!left || !form) return;
    const stay = (event: Event) => { if (sends(event)) event.preventDefault(); }; // the field keeps the focus: without it the list closes
    form.addEventListener("mousedown", stay);
    form.addEventListener("submit", hold, true);
    return () => {
      form.removeEventListener("mousedown", stay);
      form.removeEventListener("submit", hold, true);
    };
  }, [left]);
  const inDialog = use(InDialog), phone = usePhone();
  // Stays when the list closes: the ✕ and the chips must not move away from the press that closes it.
  const [grown, setGrown] = useState(false);
  if (open && !grown) setGrown(true);
  // A list keeps the side it opened to, so that it does not jump while one types. In a window of another size it looks again.
  const list = useRef<HTMLDivElement>(null);
  const [sized, setSized] = useState(0);
  useEffect(() => {
    if (!open) return;
    const look = () => { if (list.current?.dataset.side !== "bottom") setSized((n) => n + 1); };
    window.addEventListener("resize", look);
    return () => window.removeEventListener("resize", look);
  }, [open]);
  // Best first: what starts with the text comes before what only has it.
  const later = ({ name, note }: Choice) => Number(!startsWith(name, wanted) && !startsWith(note ?? "", wanted));
  const has = ({ name, note }: Choice, text: string) => contains(name, text) || contains(note ?? "", text);
  const items = options.filter(({ id }) => !props.many || !props.value.includes(id)).sort((a, b) => later(a) - later(b));
  const pick = (next: Choice[] | Choice | null, details: Base.Root.ChangeEventDetails) => {
    // Base UI empties a field on Esc. Here Esc closes the layer the field is in, and what was chosen stays.
    if (details.reason === "escape-key") {
      details.cancel();
      details.allowPropagation();
      return;
    }
    if (details.reason === "item-press") before.current = null;
    setOpen(false); // so that the next Enter is for the form
    if (props.many) props.onValueChange((next as Choice[]).map(({ id }) => id));
    else props.onValueChange((next as Choice | null)?.id ?? null);
  };
  // In front of its name, while that stands there: where an input has its prefix.
  const held = chosen && !Array.isArray(chosen) && typed === shown && (chosen.user || chosen.icon) && (
    <span aria-hidden="true" className="pointer-events-none -ml-[3px] grid w-8 shrink-0 place-items-center max-sm:w-10"><Start {...chosen} /></span>
  );
  const input = (
    <Base.Input
      ref={field}
      aria-label={name}
      onKeyDown={(event) => {
        const { value, form } = event.currentTarget;
        if (value.trim() === shown) return;
        if (event.key === "Tab") take(); // and goes on to what is next
        if (event.key !== "Enter" || form || event.currentTarget.hasAttribute("aria-activedescendant")) return; // `hold` answers for a form
        event.preventBaseUIHandler(); // which closes the list
        setOpen(true);
      }}
      placeholder={Array.isArray(chosen) && chosen.length > 0 ? undefined : placeholder}
      // The text stands where that of an input and a select does: the padding at the left, and that below, which lifts it by 1 px.
      className={cn("h-6 min-w-16 flex-1 bg-transparent pr-1 pb-0.5 pl-[5px] outline-none placeholder:text-faint placeholder:text-ellipsis max-sm:-my-1.5 max-sm:h-11 max-sm:pr-2 max-sm:pb-0 max-sm:pl-[9px]", held && "pl-0 max-sm:pl-0", Array.isArray(chosen) && chosen.length > 0 && "max-sm:pl-[7px]")}
    />
  );
  return (
    <Base.Root<Choice, boolean>
      multiple={props.many ?? false}
      items={cleared ? [] : items}
      itemToStringLabel={(choice) => choice.name}
      isItemEqualToValue={(a, b) => a.id === b.id}
      filter={has}
      value={chosen}
      onValueChange={pick}
      onInputValueChange={write}
      // Its side is chosen once, so it waits for a sheet that is still on its way up: down there is no room below the field. A dialog in a wide window is in its place at once, and who types on right behind the keys that opened it has somebody ready for Enter.
      open={open && !(phone && inDialog === "coming")}
      onOpenChange={(opens, details) => {
        if (details.reason === "outside-press" && sends(details.event)) details.cancel();
        else setOpen(opens);
      }}
      // Nobody is ready for Enter while nothing is typed. "always" as in its Autocomplete, which is the same code: a list that opens again with the text still there has one ready too.
      autoHighlight={(wanted ? "always" : false) as boolean}
      disabled={disabled}
    >
      <Base.InputGroup
        data-slot="combobox"
        // A phone's sheet grows to have room for the list. `Field` makes it.
        data-room={(inDialog && grown) || undefined}
        className={cn(
          "peer flex min-h-8 w-full items-center rounded-md border border-input bg-card px-[3px] py-[3px] text-sm transition-colors not-has-[input:disabled]:cursor-text not-has-[input:disabled]:hover:bg-accent has-[input:disabled]:opacity-50 has-[input:focus-visible]:focus-ring has-[input[data-invalid]]:border-destructive max-sm:min-h-11 max-sm:py-[5px]",
          className,
        )}
      >
        {Array.isArray(chosen) ? (
          <Base.Chips aria-label={chosen.length > 0 ? "Chosen" : undefined} className={cn("flex min-w-0 flex-1 flex-wrap items-center gap-1 max-sm:gap-y-3", chosen.length > 0 && "max-sm:pl-0.5")}>
            {chosen.map((choice) => (
              <Base.Chip
                key={choice.id}
                aria-label={choice.name}
                className="relative flex h-6 max-w-full min-w-0 items-center gap-1 rounded-sm border border-input bg-accent pl-[3px] focus-visible:outline-offset-0 max-sm:h-8"
              >
                <Start {...choice} />
                <span title={choice.name} className="truncate">{choice.name}</span>
                {choice.user?.kind === "bot" && <Tag>Bot</Tag>}
                {/* On a phone all of the chip is the button, 44 px high: the ✕ alone would be too small. */}
                <Base.ChipRemove
                  aria-label={`Remove ${choice.name}`}
                  className="-mr-px grid size-6 shrink-0 place-items-center rounded-sm text-muted-foreground hover:bg-pressed hover:text-foreground focus-visible:outline-offset-0 max-sm:absolute max-sm:-inset-x-px max-sm:-inset-y-[7px] max-sm:mr-0 max-sm:size-auto max-sm:justify-items-end max-sm:pr-1.5 max-sm:hover:bg-transparent"
                >
                  <Icon name="close" />
                </Base.ChipRemove>
                <span className="w-6 sm:hidden" />
              </Base.Chip>
            ))}
            {input}
          </Base.Chips>
        ) : (
          <>
            {held}
            {input}
            <Icon name="chevron-down" className="pointer-events-none mr-1 text-muted-foreground max-sm:mr-2 max-sm:size-5" />
          </>
        )}
      </Base.InputGroup>
      <Base.Portal container={use(Layer)}>
        <Base.Positioner key={sized} sideOffset={8} className="z-60">
          <Base.Popup ref={list} className={cn(card, "max-h-[min(var(--available-height),298px)] w-(--anchor-width) p-1", inDialog && "max-sm:max-h-[min(var(--available-height),208px,var(--screen)*.9-230px)]")}>
            <Base.Empty>{open && <p className="px-2 py-1.5 text-muted-foreground max-sm:py-3">{empty(typed)}</p>}</Base.Empty>
            <Base.List>
              {(choice: Choice) => (
                <Base.Item key={choice.id} value={choice} className={found}>
                  <Start {...choice} />
                  <Found name={choice.name} note={choice.note} match={wanted} />
                  {choice.user?.kind === "bot" && <Tag>Bot</Tag>}
                  <Base.ItemIndicator className="ml-auto"><Icon name="check" /></Base.ItemIndicator>
                </Base.Item>
              )}
            </Base.List>
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
