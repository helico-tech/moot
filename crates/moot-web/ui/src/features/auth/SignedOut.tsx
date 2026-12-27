import { Allow as AllowPage } from "./Allow";
import { CardSkeleton } from "./Card";
import { Invite as InvitePage } from "./Invite";
import { Link as LinkPage } from "./Link";
import { Login as LoginPage } from "./Login";
import { Passkeys } from "./Passkeys";
import { Setup as SetupPage } from "./Setup";

/* What `pages.ts` loads late. Each of them goes on to a passkey. */
export const Allow = () => <Passkeys loading={<CardSkeleton />}><AllowPage /></Passkeys>;
export const Setup = () => <Passkeys><SetupPage /></Passkeys>;
export const Login = () => <Passkeys><LoginPage /></Passkeys>;
export const Link = () => <Passkeys><LinkPage /></Passkeys>;
export const Invite = () => <Passkeys loading={<CardSkeleton />}><InvitePage /></Passkeys>;
