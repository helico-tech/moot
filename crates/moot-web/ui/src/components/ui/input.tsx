import { Input as Base } from "@base-ui/react/input";
import { type ComponentProps, type ReactNode, type Ref, useImperativeHandle, useRef } from "react";
import { cn } from "@/lib/utils";
import { Icon, type IconName } from "./icon";
import { IconButton } from "./icon-button";
import { Kbd } from "./kbd";

/** The box around a line of text: it has the border, the ground and the ring. */
export const frame = {
  base: "relative flex w-full min-w-0 rounded-md border border-input bg-card text-sm transition-colors hover:bg-accent has-[>:disabled]:opacity-50 has-[>input:focus-visible]:focus-ring has-[>input[data-invalid]]:border-destructive max-sm:h-11",
  md: "h-8",
  lg: "h-10",
};
/** The text itself. It lies over the border of the box too, so that every pixel of it can be pressed. */
export const line = {
  base: "-m-px min-w-0 flex-1 rounded-md border border-transparent text-ellipsis outline-none placeholder:text-faint placeholder:text-ellipsis max-sm:px-3",
  md: "px-2",
  lg: "px-3",
};

const PREFIX = { "#": "hash", "@": "at" } as const;

export type InputProps = Omit<Base.Props, "className" | "size" | "prefix" | "render"> & {
  size?: "md" | "lg";
  /** Stands before what is typed and is no part of it. */
  prefix?: "#" | "@";
  icon?: IconName;
  /** What stands before what is typed when it is more than a sign, such as the server of an address. */
  before?: string;
  /** An `IconButton` of size `sm`, at the end. */
  suffix?: ReactNode;
  className?: string;
};

/** One line of text. Its name comes from the `Field` around it, or else from `aria-label`: a placeholder is no name. */
export function Input({ size = "md", prefix, icon, before, suffix, className, ...props }: InputProps) {
  const drawn = prefix ? PREFIX[prefix] : icon, sign = drawn && <Icon name={drawn} className="max-sm:size-5" />;
  return (
    <Base
      {...props}
      render={(input, { disabled }) => (
        <div data-slot="input" className={cn(frame.base, frame[size], className)}>
          {sign && (
            <span aria-hidden="true" className={cn("pointer-events-none absolute inset-y-0 left-0 grid w-8 place-items-center text-muted-foreground max-sm:w-10", size === "lg" && "sm:w-9 sm:justify-items-start sm:pl-3")}>
              {sign}
            </span>
          )}
          {before && (
            // It looks like part of the box, so a press on it is one on the box.
            <span title={before} onPointerDown={(event) => { event.preventDefault(); event.currentTarget.parentElement?.querySelector("input")?.focus(); }} className={cn("max-w-3/5 shrink-0 cursor-text self-center truncate text-muted-foreground", size === "lg" ? "pl-3" : "pl-2 max-sm:pl-3")}>
              {before}
            </span>
          )}
          <input {...input} className={cn(line.base, line[size], before && "pl-0 max-sm:pl-0", sign && (size === "lg" ? "pl-9 max-sm:pl-10" : "pl-8 max-sm:pl-10"))} />
          {suffix && <Suffix size={size} inert={disabled}>{suffix}</Suffix>}
        </div>
      )}
    />
  );
}

/** Holds the button at the end of the box. On a phone it lies over the border, so that it is 44 px high like the box; its ground does not. A box that is off dims it already. */
export const Suffix = ({ size, inert, children }: { size: "md" | "lg"; inert?: boolean; children: ReactNode }) => (
  <span inert={inert} className={cn("flex items-center pr-px in-[:has(>:disabled)]:*:opacity-100 max-sm:-m-px max-sm:pr-0 max-sm:*:bg-clip-padding", size === "lg" && "pr-1")}>{children}</span>
);

/** Looks like an input to search with, and opens what one searches in. `keys` opens it too. Its icon and its text stand right above those of the sidebar's rows. */
export const SearchButton = ({ label, keys, className, ...props }: { label: string; keys?: string } & Omit<ComponentProps<"button">, "children">) => (
  <button type="button" aria-haspopup="dialog" data-slot="search-button" className={cn(frame.base, frame.md, "items-center gap-2.5 pr-2 pl-[9px] text-left text-faint select-none active:bg-pressed max-sm:gap-2 max-sm:pr-3 max-sm:pl-[7px]", className)} {...props}>
    <Icon name="search" className="text-muted-foreground max-sm:size-5" />
    <span className="flex-1 truncate">{label}</span>
    {keys && <span aria-hidden="true" className="max-sm:hidden"><Kbd keys={keys} /></span>}
  </button>
);

type SearchProps = Omit<InputProps, "prefix" | "icon" | "suffix" | "value" | "defaultValue" | "onValueChange" | "ref"> & {
  value: string;
  onValueChange: (value: string) => void;
  ref?: Ref<HTMLInputElement>;
};

/** An input to search with: a magnifying glass, and a button that empties it. */
export function SearchInput({ value, onValueChange, ref, ...props }: SearchProps) {
  const input = useRef<HTMLInputElement>(null);
  useImperativeHandle(ref, () => input.current!);
  const clear = () => { onValueChange(""); input.current?.focus(); };
  return (
    <Input
      ref={input}
      icon="search"
      enterKeyHint="search"
      value={value}
      onValueChange={(text) => onValueChange(text)}
      suffix={value && <IconButton icon="close" label="Clear" size="sm" onClick={clear} />}
      {...props}
    />
  );
}
