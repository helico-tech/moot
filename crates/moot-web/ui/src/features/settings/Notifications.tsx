import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { sorry } from "@/api/failed";
import { numberOf } from "@/api/client";
import { type Level, setMyNotify } from "@/api/notify";
import { useBoot } from "@/app/boot";
import { myLevel } from "@/features/conversation/channels";
import { turnOff, turnOffAll, turnOn, usePushes, WHY, whyNot } from "@/app/push";
import { Button } from "@/components/ui/button";
import { FormNotice } from "@/components/ui/form-notice";
import { RadioGroup } from "@/components/ui/radio-group";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast";
import { pageOf } from "@/lib/focus";
import { Content, OnlyHere } from "./Content";

const LEVELS: { value: Level; label: string }[] = [
  { value: "mentions", label: "Mentions, direct messages and my threads" },
  { value: "all", label: "Every message" },
  { value: "none", label: "Nothing" },
];

/** `/settings/notifications`: whether this device shows any, and what for. */
export function Notifications() {
  const { me } = useBoot(), qc = useQueryClient();
  return (
    <Content>
      <OnlyHere />
      <section>
        <h2 className="mb-3 text-sm font-semibold">On this device</h2>
        <Device />
      </section>
      <section className="mt-8 border-t pt-6">
        <h2 id="about" className="mb-3 text-sm font-semibold max-sm:mb-1">Notify me about</h2>
        <RadioGroup aria-labelledby="about" options={LEVELS} value={myLevel(me)} onValueChange={(level) => void setMyNotify(qc, level)} />
        <p className="mt-3 text-sm text-muted-foreground">Set one channel apart with the bell at its top.</p>
      </section>
      <section className="mt-8 border-t pt-6">
        <h2 className="mb-3 text-sm font-semibold">On all my devices</h2>
        <Everywhere />
      </section>
    </Content>
  );
}

/** One switch, or why there is none. */
function Device() {
  const pushes = usePushes(), [next, setNext] = useState<boolean>();
  if (pushes !== "on" && pushes !== "off") return <Why kind={pushes === "blocked" ? "warn" : "info"}>{WHY[pushes]}</Why>;
  const change = async (on: boolean) => {
    if (next !== undefined) return; // the browser is still asking, or the server has not answered
    setNext(on);
    try {
      await (on ? turnOn() : turnOff());
    } catch (error) {
      if (on) toast(whyNot(error), { kind: "error", number: numberOf(error) });
      else sorry(error);
    }
    setNext(undefined);
  };
  // On a phone the text has two lines, with room for a finger below them that the gap to the next part has already.
  return <div className="max-sm:-mb-2.5"><Switch label="Show notifications on this device, even when moot is closed." checked={next ?? pushes === "on"} onCheckedChange={(on) => void change(on)} /></div>;
}

/** For who has lost one, or wants quiet: also where this device has none. */
function Everywhere() {
  const { workspace } = useBoot(), [sending, setSending] = useState(false);
  const press = async () => {
    setSending(true);
    try {
      await turnOffAll();
      toast(`You get no more notifications from ${workspace.name}.`);
    } catch (error) { sorry(error); }
    setSending(false);
  };
  return <Button loading={sending} onClick={() => void press()}>Turn off on all my devices</Button>;
}

function Why({ kind, children }: { kind: "warn" | "info"; children: string }) {
  const place = useRef<HTMLDivElement>(null);
  // It can take the place of the switch that was just pressed: the page then has the focus, and not nobody.
  useEffect(() => { if (document.activeElement === document.body) pageOf(place.current)?.focus(); }, []);
  return <div ref={place} className="max-w-120"><FormNotice kind={kind}>{children}</FormNotice></div>;
}
