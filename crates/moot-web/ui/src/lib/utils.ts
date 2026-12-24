import { createCn } from "cn/config";

/**
 * Joins class names; of two that clash the last wins. It must know our text sizes: to it, an unknown text-<name> is a
 * colour, and cn("text-title", "text-muted-foreground") would drop the size.
 */
export const cn = createCn({
  extend: { classGroups: { "font-size": [{ text: ["tag", "code", "title", "hero"] }] } },
});
