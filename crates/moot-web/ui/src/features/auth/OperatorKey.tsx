import { useRef, useState } from "react";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";

/** A pasted key is not a link. Read it once, without putting it in the tab’s saved fields or the address. */
export function useOperatorKey(kind: "setup" | "rescue", busy = false) {
  const input = useRef<HTMLInputElement>(null), [error, setError] = useState<string>();
  const hint = kind === "setup" ? "Paste the 43 characters of your setup key." : "Paste only the 43 characters after the last colon.";
  const take = () => {
    const key = input.current?.value ?? "";
    if (input.current) input.current.value = "";
    if (!/^[A-Za-z0-9_-]{43}$/.test(key)) {
      setError(`Enter the 43 characters of your ${kind} key.`);
      return;
    }
    setError(undefined);
    return key;
  };
  const refuse = () => setError(kind === "setup" ? "That setup key didn’t work. Check it and try again." : "That rescue key didn’t work. Check it or make a new one.");
  const field = (
    <Field label={kind === "setup" ? "Setup key" : "Rescue key"} hint={hint} error={error}>
      <Input ref={input} type="password" size="lg" autoFocus readOnly={busy} autoComplete="one-time-code" autoCapitalize="none" spellCheck={false} />
    </Field>
  );
  return { field, take, refuse };
}
