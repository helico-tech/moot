import { useEffect, useRef, useState } from "react";
import { shortcut } from "@/lib/keys";
import { cn } from "@/lib/utils";
import { Button } from "./button";

type Says = "copy" | "copied" | "press";

type Props = {
  /** What it is, for screen readers: "Invite link". */
  label: string;
  value: string;
  /** For text of more than one line, or a long one that has to be read whole. */
  block?: boolean;
  /** Only the kit sets it, to show each state. Otherwise the button says what came of the last press. */
  says?: Says;
  className?: string;
};

/** A text to take along, and the button that copies it. */
export function CopyField({ label, value, block = false, says: shown, className }: Props) {
  const text = useRef<HTMLElement>(null);
  const [last, setLast] = useState<{ says: Says }>({ says: "copy" }); // an object, so that each press is a new one and starts the 2 seconds again
  const says = shown ?? last.says;

  useEffect(() => {
    if (last.says !== "copied") return;
    const timer = setTimeout(() => setLast({ says: "copy" }), 2000);
    return () => clearTimeout(timer);
  }, [last]);

  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      setLast({ says: "copied" });
    } catch {
      // On plain HTTP a browser has no clipboard for us. The old way mostly works; if not, the text is selected for the person.
      getSelection()?.selectAllChildren(text.current!);
      setLast({ says: document.execCommand("copy") ? "copied" : "press" });
    }
  }

  return (
    <div
      role="group"
      aria-label={label}
      data-slot="copy-field"
      onCopy={() => setLast({ says: "copied" })}
      className={cn("w-full rounded-md border bg-code", !block && "flex h-8 items-center max-sm:h-11", className)}
    >
      <Button
        variant="ghost"
        size="sm"
        icon={says === "copied" ? "check" : "copy"}
        onClick={copy}
        className={cn("m-px min-w-22 justify-start max-sm:-m-px max-sm:min-w-29", block ? "float-right" : "order-last", says === "copied" && "[&_svg]:text-ok")}
      >
        <span aria-live="polite">{says === "copied" ? "Copied" : says === "press" ? `Press ${shortcut("Mod+C")}` : "Copy"}</span>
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
}
