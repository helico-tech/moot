import { cp, mkdtemp, rm } from "node:fs/promises";
import path from "node:path";
import { hosted } from "./host";
import { TEMP } from "./server";
import { DAYS, stroopwafelSoftware, saveTeam } from "./worker-team";

/**
 * Before the tests on the Worker: makes the team once for each day that they use, and each test begins with a copy. To make it takes over
 * a hundred calls and some restarts, which was half of the time of those tests.
 */
export default async function setup() {
  const teams = await mkdtemp(path.join(TEMP, "moot-teams-"));
  const remove = () => rm(teams, { recursive: true, force: true });
  try {
    await Promise.all(DAYS.map(async (day) => {
      const server = await hosted({ kind: "team", env: day ? { MOOT_TEST_NOW: day } : {} });
      try {
        await stroopwafelSoftware(server, day);
        await server.stop();
        await cp(server.dir, saveTeam(teams, day, server.teamKeys), { recursive: true });
      } finally { await server.remove(); }
    }));
    process.env.MOOT_E2E_TEAMS = teams;
  } catch (error) { await remove(); throw error; }
  return remove;
}
