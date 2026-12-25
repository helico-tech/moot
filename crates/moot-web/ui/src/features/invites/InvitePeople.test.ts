import { expect, test } from "vitest";
import { isLocal } from "./InvitePeople";

test("a link to this computer is told from one that others can open", () => {
  for (const host of ["localhost", "127.0.0.1", "[::1]"]) {
    expect(isLocal(`http://${host}/invite#x`), host).toBe(true);
    expect(isLocal(`http://${host}:8484/invite#x`), `${host} with a port`).toBe(true);
  }
  for (const url of ["https://chat.example.com/invite#x", "http://192.168.1.5:8484/invite#x", "https://localhost.example.com/invite#x"]) {
    expect(isLocal(url), url).toBe(false);
  }
});
