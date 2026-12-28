import { useEffect, useRef, useState } from "react";
import { copy } from "@/lib/copy";
import { shortcut } from "@/lib/keys";
import { onTouch } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { Button } from "./button";

type Says = "copy" | "copied" | "press";

type Props = {
  /** What it is, for screen readers: "Invite link". */
  label: string;
  value: string;
  /** It says above it what it is, where nothing else does. */
  named?: boolean;
  /** For text of more than one line, or a long one that has to be read whole. */
  block?: boolean;
  /** Only the kit sets it, to show each state. Otherwise the button says what came of the last press. */
  says?: Says;
  className?: string;
};

/** A text to take along, and the button that copies it. */
export function CopyField({ label, value, named = false, block = false, says: shown, className }: Props) {
  const text = useRef<HTMLElement>(null);
  const [last, setLast] = useState<{ says: Says }>({ says: "copy" }); // an object, so that each press is a new one and starts the 2 seconds again
  const says = shown ?? last.says;

  useEffect(() => {
    if (last.says !== "copied") return;
    const timer = setTimeout(() => setLast({ says: "copy" }), 2000);
    return () => clearTimeout(timer);
  }, [last]);

  async function press() {
    const done = await copy(value);
    if (!done) getSelection()?.selectAllChildren(text.current!); // for the person, who then presses the keys
    setLast({ says: done ? "copied" : "press" });
  }

  const field = (
    <div
      role="group"
      aria-label={label}
      data-slot="copy-field"
      onCopy={() => setLast({ says: "copied" })}
      className={cn("w-full rounded-md border border-input bg-code", !block && "flex h-8 items-center max-sm:h-11", className)}
    >
      <Button
        variant="ghost"
        size="sm"
        icon={says === "copied" ? "check" : "copy"}
        onClick={press}
        className={cn("m-px min-w-22 max-sm:-m-px max-sm:min-w-29", block ? "float-right" : "order-last", says === "copied" && "[&_svg]:text-ok")}
      >
        <span aria-live="polite">{says === "copied" ? "Copied" : says === "press" ? (onTouch() ? "Hold to copy" : `Press ${shortcut("Mod+C")}`) : "Copy"}</span>
      </Button>
      <code
        ref={text}
        title={block ? undefined : value}
        className={cn("block px-2 font-mono text-code max-sm:px-3", block ? "py-[5px] wrap-anywhere whitespace-pre-wrap max-sm:py-3" : "min-w-0 flex-1 truncate")}
      >
        {value}
      </code>
    </div>
  );
  return named ? <div className="flex flex-col gap-1"><span aria-hidden className="text-xs font-medium">{label}</span>{field}</div> : field;
}
