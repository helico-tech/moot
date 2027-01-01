import { type ReactNode, useRef, useState } from "react";
import { Code } from "@/components/ui/code";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { TextLink } from "@/components/ui/text-link";

export const KeySteps = ({ children }: { children: ReactNode }) => (
  <ol className="mb-4 list-decimal space-y-2 pl-6 text-sm text-pretty text-muted-foreground">
    <li>On the <TextLink href="https://github.com/helico-tech/moot/blob/main/deploy/cloudflare/operator-key.html" newTab>key page</TextLink>, press Download raw file.</li>
    <li>Open the downloaded file in your browser.</li>
    {children}
  </ol>
);

/** A pasted key is not a link. Read it once, without putting it in the tab’s saved fields or the address. */
export function useOperatorKey(kind: "setup" | "rescue", cloudflare?: boolean, busy = false) {
  const input = useRef<HTMLInputElement>(null), [error, setError] = useState<"missing" | "refused">();
  const paste = kind === "setup"
    ? cloudflare ? <>Paste the 43-character key you saved as <Code>MOOT_SETUP_KEY</Code>. Cloudflare doesn’t show it again.</> : "Paste the 43 characters after # in the setup link."
    : cloudflare ? "Use Copy key for moot, or paste only the 43 characters after the last colon in the Worker secret." : "Paste the 43 characters after # in the sign-in link.";
  const lost = cloudflare ? "Lost it? Go back and make a new one." : "Lost the link? Make a new one on the server.";
  const take = () => {
    const key = input.current?.value ?? "";
    if (input.current) input.current.value = "";
    if (!/^[A-Za-z0-9_-]{43}$/.test(key)) {
      setError("missing");
      return;
    }
    setError(undefined);
    return key;
  };
  const refuse = () => setError("refused");
  const clear = () => setError(undefined);
  const spaced = (text: ReactNode) => kind === "setup" && cloudflare ? <span className="block pt-[calc(var(--spacing)+1px)]">{text}</span> : text;
  const hint = kind === "setup" ? <>{paste} {lost}</> : paste;
  const field = (
    <Field label={kind === "setup" ? "Setup key" : "Rescue key"} hint={spaced(hint)} error={error && spaced(<>{error === "missing" ? `Enter the ${kind} key. ` : `That ${kind} key didn’t work. `}{hint}{error === "refused" && kind === "rescue" && " Check it or make a new one."}</>)}>
      <Input ref={input} type="password" size="lg" autoFocus readOnly={busy} autoComplete="one-time-code" autoCapitalize="none" spellCheck={false} />
    </Field>
  );
  return { field, take, refuse, clear };
}
