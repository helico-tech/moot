// Checked by tsc, never run: the types follow the operation's name.
import { call } from "./client";

export async function proof() {
  const info = await call("server.info", {});
  info.version satisfies string;
  info.name satisfies string | null;
  // @ts-expect-error no such field in the input
  await call("server.info", { colour: "red" });
  // @ts-expect-error no such operation
  await call("server.inof", {});
  // @ts-expect-error no such field in the output
  info.title;
}
