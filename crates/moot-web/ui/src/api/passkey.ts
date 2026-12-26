import { deviceName } from "@/lib/device";
import { NoPasskey, type Output } from "./client";

/* The browser's own part, between the `….start` and the `….finish` of an operation: docs/references/passkeys.md, "In the browser". */

type Start = Output<"auth.start">;

/** What `….start` answers has the options one level down. */
const optionsOf = <T,>({ options }: Start) => options.publicKey as T;

/** What the browser gave, in the form in which it is sent. Without one, or when the person closed the window, it says `no`. */
async function answer(asked: Promise<Credential | null>, no: string) {
  const given = await asked.catch((error: unknown) => {
    throw new NoPasskey(error instanceof DOMException && error.name === "InvalidStateError" ? "This device already has a passkey for you." : no);
  });
  if (!given) throw new NoPasskey(no);
  return { ...(given as PublicKeyCredential).toJSON() };
}

/** Asks for a new passkey. What it gives goes into the `….finish`. */
export async function makePasskey(start: Start) {
  const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(optionsOf(start));
  const credential = await answer(navigator.credentials.create({ publicKey }), "No passkey was made. Try again.");
  return { attempt: start.attempt, credential, name: deviceName() };
}

/** Asks for a passkey that is there. `no`: what to say without one. */
export async function showPasskey(start: Start, no = "No passkey was used. Try again.") {
  const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(optionsOf(start));
  const credential = await answer(navigator.credentials.get({ publicKey }), no);
  return { attempt: start.attempt, credential };
}
