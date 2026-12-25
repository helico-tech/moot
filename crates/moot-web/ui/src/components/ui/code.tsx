/** A command inside a line of text. It is short, and does not break: half of it is no command. */
export const Code = ({ children }: { children: string }) => (
  <code className="rounded-sm border bg-code px-1 font-mono text-code whitespace-nowrap">{children}</code>
);
