import { useState } from "react";
import { Page } from "@/app/Page";
import { getTheme, setTheme } from "@/app/theme";
import { Field } from "@/components/ui/field";
import { Segmented } from "@/components/ui/segmented";
import { BACK } from "./SettingsNav";

const THEMES = [{ value: "system", label: "System", icon: "device" }, { value: "light", label: "Light", icon: "sun" }, { value: "dark", label: "Dark", icon: "moon" }] as const;

/** `/settings`: what holds for this browser alone. */
export default function Settings() {
  const [theme, choose] = useState(getTheme);
  return (
    <Page title="Settings" back={BACK}>
      <section className="max-w-180 px-8 py-6 max-sm:px-(--gutter)">
        <h2 className="mb-4 text-sm font-semibold">On this device</h2>
        <Field label="Theme">
          <Segmented options={[...THEMES]} value={theme} onValueChange={(next) => { setTheme(next); choose(next); }} />
        </Field>
      </section>
    </Page>
  );
}
