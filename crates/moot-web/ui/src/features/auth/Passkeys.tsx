import type { ReactNode } from "react";
import { useServer } from "@/app/server";
import { Code } from "@/components/ui/code";
import { OutLink, RUN_IT } from "@/components/ui/out-link";
import { TextLink } from "@/components/ui/text-link";
import { Card } from "./Card";

/**
 * Around every page that goes on to a passkey. Where none can work it says why in the place of the page, before anybody has typed
 * anything or used a link up. `loading`: what stands there until that is known.
 */
export function Passkeys({ loading = null, children }: { loading?: ReactNode; children: ReactNode }) {
  const { openAt, demo, isPending } = useServer(), { hostname, port, pathname, hash } = location;
  if (isPending) return loading;
  if (!isSecureContext || /^[\d.]+$|^\[/.test(hostname)) return (
    <Card title="moot needs HTTPS here" text={`You sign in with a passkey, and browsers allow that only on a secure address with a name. On the computer that runs moot, open http://localhost${port && `:${port}`}. For everybody else, put HTTPS in front of it.`}>
      <div className="flex text-sm"><OutLink href={RUN_IT}>How to do that</OutLink></div>
    </Card>
  );
  if (openAt) return (
    <Card
      title="Passkeys do not work at this address"
      text={<>Open moot at <TextLink href={openAt + pathname + hash}>{openAt}</TextLink>. Whoever runs it sets the address with MOOT_URL.</>}
    />
  );
  // Nobody needs a passkey to look at the demo, or to say yes in it.
  if (!(demo && (pathname === "/login" || pathname === "/account/allow")) && !(window.PublicKeyCredential as Partial<typeof PublicKeyCredential> | undefined)?.parseCreationOptionsFromJSON) return (
    <Card title="This browser can’t use passkeys" text="Update it, or open moot in a new Chrome, Edge, Firefox or Safari." />
  );
  return children;
}

/**
 * A command for the server. Without the address of this page, moot makes a link for `localhost`. With it the command is mostly longer
 * than a line: then it is a box of its own between the lines. No full stop after it, which would stand alone.
 */
export const Command = ({ children }: { children: string }) => (
  location.hostname === "localhost" ? <Code>{`moot ${children}`}</Code> : <span className="my-1 inline-block max-w-full"><Code>{`moot ${children} --url ${location.origin}`}</Code></span>
);
