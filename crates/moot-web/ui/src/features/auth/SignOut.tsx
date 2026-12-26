import { useState } from "react";
import { ApiError, call, words } from "@/api/client";
import { Button } from "@/components/ui/button";
import { FormNotice } from "@/components/ui/form-notice";
import { TextButton } from "@/components/ui/text-button";
import { goTo } from "@/lib/address";
import { forget } from "@/lib/kept";

/** Signs this browser out from a page of the server. Those of a workspace have their own way: their stream says it too. */
function useSignOut() {
  const [leaving, setLeaving] = useState(false), [failure, setFailure] = useState<string>();
  const signOut = async () => {
    setLeaving(true);
    setFailure(undefined);
    try {
      await call("auth.logout", {});
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 401)) { // else it was over already
        setFailure(words(error));
        setLeaving(false);
        return;
      }
    }
    forget();
    goTo("/login");
  };
  return { leaving, signOut: () => void signOut(), failed: failure && <div className="mb-4"><FormNotice kind="error">{failure}</FormNotice></div> };
}

/** The one thing that is left to do on a page. */
export function SignOut() {
  const { leaving, signOut, failed } = useSignOut();
  return <>{failed}<Button size="lg" className="w-full" loading={leaving} onClick={signOut}>Sign out</Button></>;
}

/** The last line of such a page: as whom one is here, and the way out. */
export function SignedInAs({ name }: { name: string }) {
  const { leaving, signOut, failed } = useSignOut();
  return (
    <div className="mt-6 max-sm:mt-3">
      {failed}
      <p className="flex flex-wrap items-center gap-x-1 text-sm text-muted-foreground">
        <span className="min-w-0 wrap-anywhere">Signed in as {name}.</span>
        <TextButton loading={leaving} onClick={signOut}>Sign out</TextButton>
      </p>
    </div>
  );
}
