import { execFileSync } from "node:child_process";
import { access, constants, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

/** The one installed before this checkout, not a second build of this checkout. */
export async function withReleasedMoot(run: (binary: string) => Promise<void>) {
  const command = (file: string, ...args: string[]) => execFileSync(file, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  let dir: string | undefined;
  try {
    let binary: string;
    try {
      if (process.env.MOOT_LAST_BIN !== undefined) binary = path.resolve(process.env.MOOT_LAST_BIN);
      else if (process.platform === "darwin") binary = path.join(command("brew", "--prefix"), "bin/moot");
      else if (process.platform === "linux") {
        dir = await mkdtemp(path.join(tmpdir(), "moot-release-"));
        binary = path.join(dir, "moot");
        const container = command("docker", "create", "--pull=always", "ghcr.io/helico-tech/moot:latest");
        try { command("docker", "cp", `${container}:/usr/local/bin/moot`, binary); }
        finally { command("docker", "rm", container); }
      } else throw new Error();
      await access(binary, constants.X_OK);
      command(binary, "--version");
    } catch {
      throw new Error("E6-03 needs the last released moot. Set MOOT_LAST_BIN to it, or leave this test out: just e2e --grep-invert E6-03");
    }
    await run(binary);
  } finally {
    if (dir) await rm(dir, { recursive: true, force: true });
  }
}
