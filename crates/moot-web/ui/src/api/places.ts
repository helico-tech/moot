import type { Op } from "./client";

/*
 * Where in the web app one does each operation: contract.md, section 1, and ADR 0008. A new row of the table does not compile without a place here,
 * and `just e2e` fails when no page called it there. docs/design/testing.md, section 4.1, says how.
 */

/** What only a page and its browser say to each other: `steps!` in moot-api. A test holds this list against the document. */
export type Step =
  | "setup.start" | "setup.finish"
  | "auth.start" | "auth.finish" | "auth.use_link" | "auth.use_provider" | "auth.demo"
  | "allow.show" | "allow.answer"
  | "passkey.start" | "passkey.finish"
  | "provider.start" | "provider.again"
  | "invite.start" | "invite.finish" | "invite.use_provider"
  | "push.key" | "push.keep"
  | "presence.set" | "client.report";
/** What somebody can do: a row of the table. */
export type Row = Exclude<Op, Step>;
/** The ways to moot that are no operation, in every workspace: the events as they happen, and the bytes of a file. */
export const ROUTES = ["GET /events", "GET /files", "POST /files"] as const;
/** What a page never has to send: the pages of a list, and the question of a program, which nobody with a browser needs. */
export const NEVER = ["limit", "cursor", "question"] as const;

export type Place = {
  /** The route of the app. `/` is that of the server. */
  at: string;
  /** What one presses there. Nothing: it comes with the page. */
  press: string;
  /** What brings it, when the page never asks for the row by itself: many at once, or through the browser. */
  by?: Row | Step | (typeof ROUTES)[number];
  /** The fields that no page sends. */
  without?: (typeof NEVER)[number][];
};

export const PLACES = {
  "server.check": { at: "/server/health", press: "" },
  "server.list_problems": { at: "/server/health", press: "" },
  "server.set_log": { at: "/server/health", press: "Log more" },
  "server.list_actions": { at: "/server/actions", press: "" },
  "server.info": { at: "/login", press: "" },
  "auth.list_sessions": { at: "/settings/account", press: "" },
  "auth.logout": { at: "/c/:channel", press: "Sign out" },
  "auth.revoke_session": { at: "/settings/account", press: "Sign out", without: ["question"] },
  "account.show": { at: "/", press: "" },
  "account.update": { at: "/settings/account", press: "Save" },
  "account.list": { at: "/server/people", press: "", without: ["cursor"] },
  "account.sign_in_link": { at: "/settings/account", press: "Add a device", without: ["question"] },
  "account.set_admin": { at: "/server/people", press: "Make server admin", without: ["question"] },
  "account.create_token": { at: "/account/tokens", press: "New token", without: ["question"] },
  "account.list_tokens": { at: "/account/tokens", press: "" },
  "account.revoke_token": { at: "/account/tokens", press: "Revoke" },
  "passkey.create": { at: "/settings/account", press: "Make a passkey here", by: "passkey.finish" },
  "passkey.list": { at: "/settings/account", press: "" },
  "passkey.update": { at: "/settings/account", press: "Rename" },
  "passkey.delete": { at: "/settings/account", press: "Remove", without: ["question"] },
  "provider.connect": { at: "/settings/account", press: "Connect", by: "provider.start" },
  "provider.disconnect": { at: "/settings/account", press: "Disconnect", without: ["question"] },
  "workspace.list": { at: "/server/workspaces", press: "" },
  "workspace.create": { at: "/server/workspaces", press: "New workspace" },
  "workspace.delete": { at: "/server/workspaces", press: "Delete", without: ["question"] },
  "workspace.restore": { at: "/server/workspaces", press: "Restore" },
  "invite.show": { at: "/invite", press: "" },
  "invite.join": { at: "/invite", press: "Join" },

  "client.boot": { at: "/c/:channel", press: "" },
  "event.list": { at: "/c/:channel", press: "", by: "GET /events" },
  "workspace.list_actions": { at: "/settings/actions", press: "" },
  "workspace.update": { at: "/settings/workspace", press: "Save changes" },
  "user.list": { at: "/settings/people", press: "", by: "client.boot" },
  "user.show": { at: "/c/:channel/u/:user", press: "", by: "client.boot" },
  "user.create_bot": { at: "/settings/bots", press: "New bot" },
  "user.update": { at: "/settings/profile", press: "Save changes" },
  "user.set_role": { at: "/settings/people", press: "Make admin", without: ["question"] },
  "user.deactivate": { at: "/settings/people", press: "Deactivate" },
  "user.reactivate": { at: "/settings/people", press: "Reactivate" },
  "token.list": { at: "/settings/tokens", press: "" },
  "token.create": { at: "/settings/tokens", press: "New token", without: ["question"] },
  "token.revoke": { at: "/settings/tokens", press: "Revoke" },
  "channel.list": { at: "/channels", press: "", without: ["cursor"] },
  "channel.show": { at: "/c/:channel", press: "Add people" },
  "channel.create": { at: "/channels", press: "New channel" },
  "channel.update": { at: "/c/:channel", press: "Edit channel" },
  "channel.join": { at: "/c/:channel", press: "Join channel" },
  "channel.leave": { at: "/c/:channel", press: "Leave channel" },
  "channel.list_members": { at: "/c/:channel/people", press: "", without: ["cursor"] },
  "channel.add_member": { at: "/c/:channel", press: "Add people" },
  "channel.remove_member": { at: "/c/:channel/people", press: "Remove from channel" },
  "channel.mark_read": { at: "/c/:channel", press: "" },
  "channel.set_notify": { at: "/c/:channel", press: "Notifications" },
  "channel.archive": { at: "/c/:channel", press: "Archive channel" },
  "channel.unarchive": { at: "/c/:channel", press: "Bring it back" },
  "dm.open": { at: "/c/:channel/u/:user", press: "Message" },
  "message.list": { at: "/c/:channel", press: "", without: ["limit"] },
  "message.search": { at: "/search", press: "", without: ["limit"] },
  "message.show": { at: "/c/:channel", press: "", by: "message.list" },
  "message.send": { at: "/c/:channel", press: "Send" },
  "message.edit": { at: "/c/:channel", press: "Edit" },
  "message.react": { at: "/c/:channel", press: "React" },
  "message.unreact": { at: "/c/:channel", press: "your emoji again" },
  "message.delete": { at: "/c/:channel", press: "Delete" },
  "file.upload": { at: "/c/:channel", press: "Add files", by: "POST /files" },
  "file.download": { at: "/c/:channel", press: "Download", by: "GET /files" },
  "file.show": { at: "/c/:channel", press: "", by: "message.list" },
  "file.delete": { at: "/c/:channel", press: "Delete file" },
  "typing.start": { at: "/c/:channel", press: "" },
  "push.subscribe": { at: "/settings/notifications", press: "Show notifications on this device", by: "push.keep" },
  "push.unsubscribe": { at: "/settings/notifications", press: "Turn off on all my devices" },
  "invite.create": { at: "/settings/invites", press: "New invite", without: ["question"] },
  "invite.list": { at: "/settings/invites", press: "" },
  "invite.revoke": { at: "/settings/invites", press: "Revoke" },
  "webhook.create": { at: "/settings/webhooks", press: "New webhook", without: ["question"] },
  "webhook.list": { at: "/settings/webhooks", press: "" },
  "webhook.delete": { at: "/settings/webhooks", press: "Delete" },
} satisfies Record<Row, Place>;
