import { expect, test } from "vitest";
import { deviceName, isApple } from "./device";

const SAFARI = "AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0", CHROME = "AppleWebKit/537.36 (KHTML, like Gecko)";

test.each([
  ["Safari on iPhone", `Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) ${SAFARI} Mobile/15E148 Safari/604.1`, 5],
  ["Chrome on iPhone", "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/143.0.0.0 Mobile/15E148 Safari/604.1", 5],
  ["Safari on Mac", `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${SAFARI} Safari/605.1.15`, 0],
  ["Safari on iPad", `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${SAFARI} Safari/605.1.15`, 5],
  ["Chrome on Android", `Mozilla/5.0 (Linux; Android 10; K) ${CHROME} Chrome/143.0.0.0 Mobile Safari/537.36`, 5],
  ["Edge on Windows", `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROME} Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0`, 10],
  ["Firefox on Linux", "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0", 0],
  ["Browser", "something of its own", 0],
])("%s", (name, agent, fingers) => {
  expect(deviceName(agent, fingers)).toBe(name);
  expect(isApple(agent, fingers)).toBe(/iPhone|iPad/.test(name));
});
