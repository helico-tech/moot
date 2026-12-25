import { type ReactNode, useRef } from "react";
import { copy } from "@/lib/copy";
import { IconButton } from "./icon-button";
import { Sideways } from "./sideways";
import { toast } from "./toast";

/** A command inside a line of text. It is short, and does not break: half of it is no command. */
export const Code = ({ children }: { children: string }) => (
  <code className="rounded-sm border bg-code px-1 font-mono text-code whitespace-nowrap">{children}</code>
);

/** Lines of code in a message, as they are: a long one scrolls sideways. */
export function CodeBlock({ children }: { children: ReactNode }) {
  const box = useRef<HTMLElement>(null);
  const take = async () => {
    if (await copy(box.current!.textContent.replace(/\n$/, ""))) toast("Copied.");
    else toast("That didn’t work. Try again.", { kind: "error" });
  };
  return (
    <div role="group" aria-label="Code" className="group/code relative">
      <Sideways as="pre" ref={box}>{children}</Sideways>
      <IconButton
        icon="copy"
        label="Copy code"
        size="sm"
        variant="outline"
        onClick={() => void take()}
        className="absolute top-1 right-1 opacity-0 group-hover/code:opacity-100 focus-visible:opacity-100 pointer-coarse:hidden"
      />
    </div>
  );
}
