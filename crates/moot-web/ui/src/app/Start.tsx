import { useQuery } from "@tanstack/react-query";
import { call } from "@/api/client";

/** What `/` shows until M0-08 builds the shell around it. */
export function Start() {
  const info = useQuery({ queryKey: ["server.info"], queryFn: ({ signal }) => call("server.info", {}, signal) });
  return (
    <main className="flex min-h-dvh flex-col items-center justify-center px-6 text-center">
      <img src="/favicon.svg" alt="" className="size-10" />
      <h1 className="mt-4 text-hero">moot is running</h1>
      <p className="mt-1 text-balance text-muted-foreground">Channels and sign-in come with the next version.</p>
      <p className="mt-4 min-h-5 text-xs text-faint">{info.data ? `moot ${info.data.version}` : info.error?.message}</p>
    </main>
  );
}
