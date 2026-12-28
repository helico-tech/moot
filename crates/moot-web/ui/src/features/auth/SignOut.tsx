import { type ReactNode, useState } from "react";
import { ApiError, call } from "@/api/client";
import { said } from "@/api/failed";
import { Button } from "@/components/ui/button";
import { FormNotice } from "@/components/ui/form-notice";
import { TextButton } from "@/components/ui/text-button";
import { goTo } from "@/lib/address";
import { forget } from "@/lib/kept";

/** Signs this browser out from a page without a stream, and goes `to` another. The others have their own way: their stream says it too. */
function useSignOut(to = "/login") {
  const [leaving, setLeaving] = useState(false), [failure, setFailure] = useState<ReactNode>();
  const signOut = async () => {
    setLeaving(true);
    setFailure(undefined);
    try {
      await call("auth.logout", {});
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 401)) { // else it was over already
        setFailure(said(error));
        setLeaving(false);
        return;
      }
    }
    forget();
    goTo(to);
  };
  return { leaving, signOut: () => void signOut(), failed: failure && <div className="mb-4"><FormNotice kind="error">{failure}</FormNotice></div> };
}

/** The one thing that is left to do on a page. */
export function SignOut() {
  const { leaving, signOut, failed } = useSignOut();
  return <>{failed}<Button size="lg" className="w-full" loading={leaving} onClick={signOut}>Sign out</Button></>;
}

/** The last line of such a page: as whom one is here, and the way out. */
export const SignedInAs = ({ name }: { name: string }) => <WayOut>Signed in as {name}.</WayOut>;

/** The same where somebody else can go on: the page then starts over, and nobody is signed in. */
export const NotYou = () => <WayOut to={location.pathname}>Not you?</WayOut>;

function WayOut({ to, children }: { to?: string; children: ReactNode }) {
  const { leaving, signOut, failed } = useSignOut(to);
  return (
    <div className="mt-6 max-sm:mt-3">
      {failed}
      <p className="flex flex-wrap items-center gap-x-1 text-sm text-muted-foreground">
        <span className="min-w-0 wrap-anywhere">{children}</span>
        <TextButton loading={leaving} onClick={signOut}>Sign out</TextButton>
      </p>
    </div>
  );
}
