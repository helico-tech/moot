import { Combobox } from "@base-ui/react/combobox";

/** Whether a text has what was typed, or starts with it. Capitals and accents do not count. */
export const useFinder = () => Combobox.useFilter({ sensitivity: "base" });
