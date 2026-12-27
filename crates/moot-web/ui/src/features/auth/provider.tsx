import { useEffect, useEffectEvent } from "react";
import type { Schema } from "@/api/client";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import type { Busy } from "./press";

/* Signing in with a login provider: contract.md, section 6. The browser leaves the page for it, and comes back to one that is loaded anew. */

/** Leaves for the provider. Until the browser has gone the page stays as it is. */
export const leaveFor = ({ url }: Schema<"ToProvider">) => location.assign(url);

/** Why the browser came back and nothing was done, by the word that the server put into the address. */
const WHY: Record<string, (name: string) => string> = {
  cancelled: (name) => `You did not sign in with ${name}.`,
  late: () => "That took too long. Try again.",
  failed: (name) => `Signing in with ${name} did not work. Try again.`,
  unreachable: (name) => `moot can’t reach ${name} right now. Try again later.`,
  unknown: (name) => `No account here is connected with this one at ${name}. New here? Open your invite link. Do you have a passkey? Sign in with it, and connect ${name} in Settings, Account.`,
  taken: (name) => `Another account here is connected with this one at ${name}.`,
  other: (name) => `That is not the account at ${name} that you are connected with.`,
  stale: (name) => `${name} did not say that you signed in there just now. Ask a server admin for a sign-in link, and make a passkey.`,
};

/** Takes that word out of the address, at once: a reload does not say it again, nor does a second place on the page. */
function takeWhy() {
  const url = new URL(location.href), why = url.searchParams.get("provider");
  if (why === null) return;
  url.searchParams.delete("provider");
  history.replaceState(history.state, "", url);
  return Object.hasOwn(WHY, why) ? WHY[why] : undefined;
}

/** On a page that one can come back to: says why nothing was done. */
export function useCameBack(say: (text: string) => void) {
  const { provider } = useServer(), told = useEffectEvent(say);
  useEffect(() => {
    if (!provider) return;
    const why = takeWhy();
    if (why) told(why(provider));
  }, [provider]);
}

type Props = { name: string; busy?: Busy; disabled?: boolean; /** Else it sends the form, as the one that `byProvider` knows. */ onClick?: () => void };

/** Below the button with the passkey, as wide as that one: a name can be long. */
export const WithProvider = ({ name, busy, disabled = false, onClick }: Props) => (
  <Button {...(onClick ? { onClick } : { type: "submit", name: "provider" })} size="lg" wraps loading={busy === "provider"} disabled={disabled || busy !== undefined}>Sign in with {name}</Button>
);
/** Whether a form was sent with that button. */
export const byProvider = (button?: HTMLElement | null) => button?.getAttribute("name") === "provider";
