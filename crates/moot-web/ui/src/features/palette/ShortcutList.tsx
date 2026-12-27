import { SHORTCUTS } from "@/app/keys";
import { Kbd } from "@/components/ui/kbd";

/** What stands in `Shortcuts`. */
export const ShortcutList = () => SHORTCUTS.map(({ where, list }) => (
  <section key={where} className="shrink-0">
    <h3 className="text-xs font-medium text-faint">{where}</h3>
    <dl>
      {list.map(({ keys, does }) => (
        <div key={does} className="flex min-h-8 items-center sm:min-h-7 justify-between gap-4 border-b py-1 last:border-0">
          <dt>{does}</dt>
          <dd className="flex shrink-0 gap-3">{keys.map((one) => <Kbd key={one} keys={one} className="text-muted-foreground" />)}</dd>
        </div>
      ))}
    </dl>
  </section>
));
