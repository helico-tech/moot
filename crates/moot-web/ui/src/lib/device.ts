const SYSTEMS = [[/iPhone/, "iPhone"], [/iPad/, "iPad"], [/Android/, "Android"], [/Mac/, "Mac"], [/Windows/, "Windows"], [/CrOS/, "Chromebook"], [/Linux/, "Linux"]] as const;
// Most of them also say that they are Chrome, and nearly all that they are Safari.
const BROWSERS = [[/Edg/, "Edge"], [/OPR/, "Opera"], [/Firefox|FxiOS/, "Firefox"], [/Chrome|CriOS/, "Chrome"], [/Safari/, "Safari"]] as const;

const first = (all: readonly (readonly [RegExp, string])[], text: string) => all.find(([mark]) => mark.test(text))?.[1];

/** `fingers`: how many the screen feels at once. An iPad says that it is a Mac, and no Mac feels any. */
function systemOf(agent: string, fingers: number) {
  const system = first(SYSTEMS, agent);
  return system === "Mac" && fingers > 1 ? "iPad" : system;
}

/** What a new passkey is called until its owner calls it something else: "Safari on iPhone". */
export function deviceName(agent = navigator.userAgent, fingers = navigator.maxTouchPoints) {
  const system = systemOf(agent, fingers), browser = first(BROWSERS, agent) ?? "Browser";
  return system ? `${browser} on ${system}` : browser;
}

/** An iPhone or an iPad: all browsers there are Safari inside. */
export const isApple = (agent = navigator.userAgent, fingers = navigator.maxTouchPoints) => ["iPhone", "iPad"].includes(systemOf(agent, fingers) ?? "");
