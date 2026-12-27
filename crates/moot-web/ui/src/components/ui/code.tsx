import { type ReactNode, use, useRef } from "react";
import { copy } from "@/lib/copy";
import { Reach } from "@/lib/focus";
import { IconButton } from "./icon-button";
import { Sideways } from "./sideways";
import { toast } from "./toast";

/** A command inside a line of text. It goes to the next line whole, and breaks only when it is longer than a line. On a dialog, which has its colour in the dark, the line around it says where it is. */
export const Code = ({ children }: { children: string }) => (
  <code className="-my-px inline-block max-w-full rounded-sm border bg-code px-1 font-mono text-code wrap-anywhere in-data-[slot=dialog]:border-input">{children}</code>
);

/** Lines of code in a message, as they are: a long one scrolls sideways. */
export function CodeBlock({ children }: { children: ReactNode }) {
  const box = useRef<HTMLElement>(null), reach = use(Reach);
  const take = async () => {
    if (await copy(box.current!.textContent.replace(/\n$/, ""))) toast("Copied.");
    else toast("That didn’t work. Try again.", { kind: "error" });
  };
  return (
    <div role="group" aria-label="Code" className="group/code relative">
      <Sideways as="pre" ref={box}>{children}</Sideways>
      {/* The corner of the block, so that no half letter shows beside the button: a line that goes on fades out before it. Without a mouse the button always shows: 28 px, in the 44 px that take the press. */}
      <span className="absolute top-px right-px flex rounded-tr-lg bg-code p-[3px] before:pointer-events-none before:absolute before:inset-y-0 before:right-full before:w-4 before:bg-linear-to-r before:from-transparent before:to-code group-has-[pre:focus-visible]/code:before:hidden opacity-0 group-hover/code:opacity-100 group-has-[pre:focus-visible]/code:bg-transparent has-focus-visible:opacity-100 pointer-coarse:p-1 pointer-coarse:opacity-100">
        <IconButton
          icon="copy"
          tabIndex={reach ? undefined : -1}
          label="Copy code"
          size="sm"
          variant="outline"
          onClick={() => void take()}
          className="pointer-coarse:-m-2 pointer-coarse:size-11 pointer-coarse:rounded-xl pointer-coarse:border-8 pointer-coarse:border-transparent pointer-coarse:bg-clip-padding pointer-coarse:inset-shadow-[0_0_0_1px_var(--border-strong)]"
        />
      </span>
    </div>
  );
}
