# Changelog

What changed for people who use or host moot. Newest first.

## Unreleased

- **The API on the site.** [moot.helico.app/api](https://moot.helico.app/api) has a page for each operation, with the same call for the command line, HTTP and MCP, and a real answer. Agents can start at [llms.txt](https://moot.helico.app/llms.txt).
- A server can now have up to 32 open workspaces, up from 10.
- Cloudflare health checks no longer report an outage just because more than ten workspaces are open. Above ten they check only the server database.
- On Cloudflare, retained workspaces no longer make health checks fail just by taking up space. `server.check` includes them when there are at most 32, and otherwise reports only open workspaces. Server admins can see webhook warnings at the full workspace limit.
- On Cloudflare, the log now names the failed step of a full health check or a `server.check` measurement.
- Cloudflare releases pin a fixed version of Wrangler’s WebSocket dependency. Update archives now bring their own Wrangler. Only copies made from 0.11.0 need the [one-time installer update](deploy/cloudflare/README.md#update).
- If `moot watch` cannot connect to the live stream, it now explains that the stream does not use a proxy.
- If you host moot, the [host checklist](docs/design/release.md#checklist-for-a-host) explains how to block webhooks from reaching your own public addresses.
- **moot on Cloudflare:** the page that makes a setup or rescue key [opens with one click](https://helico-tech.github.io/moot/key). You no longer have to download it first.
- Fixed: on a phone, a press on the arrow back while a page was still loading could do nothing.
- **The demo is another team.** `moot serve --demo` now shows Stroopwafel Software, a company that makes an app for invoices, at `/stroopwafel`. Its conversations read like those of a real team.
- `Commands: moot channel list-members`, `Commands: moot channel mark-read`, `Commands: moot channel set-notify`, `Commands: moot channel show`, `Commands: moot message list`, `Commands: moot message search`, `Commands: moot message send`, `Commands: moot read`, `Commands: moot search`, `Commands: moot send`, `Commands: moot typing start`, `Commands: moot user update`: the examples and the help name channels and people of the new demo. Migration: no change needed, the commands work as before.

## 0.11.0 (2027-01-02)

- **moot on Cloudflare.** Without a server, in your own Cloudflare account, with one button: the same web app, command line, MCP and API. Updates go through a change request in your
  own repository. It needs the Workers Paid plan. There is no backup that you can download yet, and you cannot move a server that you have to Cloudflare or back.
  [How to install it, what it costs, and how to get back in](deploy/cloudflare/README.md).
- Your own message shows in the same moment that you press Enter.
- The setup page and the page for a sign-in link say step by step what to do, also for who has lost their passkey.
- Fixed: older messages no longer come in while you turn pages with the keys, and Esc ends a turn that is still going. The focus no longer gets lost when a list gets its first row
  or a row of the settings goes.
- Fixed: an open dialog makes room for a notification in the same moment that it appears.
- Fixed: the list of problems on the server no longer says that the web app broke when a browser only took one more frame to tell a size.
- `Commands: moot file upload`, `Settings: max_upload`: each user, including a bot, can have up to 1 GB of unsent files per workspace. Migration: split files larger than 1 GB even if you set a higher limit. Send or delete unsent files to make room. Sent files and avatars stay.

## 0.10.1 (2026-12-29)

- Azure Blob uploads can use a container SAS token instead of an account key or workload identity. Set `azure_sas_token_file` or supply the token through `MOOT_AZURE_SAS_TOKEN`. Replace it and restart moot before it expires.
- `Commands: moot config`, `Commands: moot serve` accept `--azure-sas-token-file`. Migration: keep existing flags. Remove any unrelated `AZURE_STORAGE_SAS_TOKEN` from the service environment if you already use another Azure credential.

- `Tests only: TEST_MOOT_STORAGE_CASE` also accepts `sqlite_azure_sas`. Migration: no change for existing cases. Run the new case only through `scripts/storage/docker.sh`, which supplies both temporary SAS tokens.

## 0.10.0 (2026-12-29)

- Fixed a phone navigation bug where pressing Back while a conversation was sliding into view could leave moot instead of returning to the conversation list.

- `Settings: AWS_ENDPOINT`, `Settings: AWS_ENDPOINT_URL`, `Settings: AWS_ENDPOINT_URL_S3`, `Settings: AWS_ENDPOINT_URL_STS`, `Settings: AZURE_ENDPOINT`, `Settings: AZURE_STORAGE_ENDPOINT`. Migration: custom endpoints remain unsupported. Unset the selected provider’s endpoint variables, including empty ones, before checking or starting the server.

- Follow the [configuration guide](docs/guide.md) or start with the [example file](docs/config.example.toml). The [settings](docs/configuration.md) and [command reference](docs/commands.md) are now separate and checked against the binary.

- Linux archives include `moot-admin` for the supplied systemd unit. Existing units still run. To adopt the new one, follow [its upgrade notes](deploy/systemd/moot.service): keep `/etc/moot.env` and the file selected by `MOOT_CONFIG` (default `/etc/moot/config.toml`), move service-only credential paths to the paired directives, and use the helper for checks and links. The environment file can be empty.
- The [Compose guide](deploy/compose/README.md) shows how to mount settings and credentials separately. The Helm chart remains limited to SQLite and local uploads.

- `Settings: config` rejects empty or whitespace-only files to catch truncated settings before opening storage. Migration: restore the settings or remove the empty file if you want defaults. Check file discovery before restarting.
- `Commands: moot setup-link`, `Commands: moot sign-in-link`, `Settings: database`, `Settings: postgres_url`. Migration: give link commands the same database and secret as the server. They ignore both first-start variables. Use `postgres_url_file` or keep `MOOT_POSTGRES_URL`. `--data` does not cancel Postgres.
- `Settings: postgres_init`, `Settings: upload_init`. Migration: for new storage only, use `moot serve` with `--postgres-init` or `--upload-init`, or keep `MOOT_POSTGRES_INIT=1` or `MOOT_UPLOAD_INIT=1`. Remove first-start flags and variables before restarting. Neither belongs in TOML.
- `Settings: uploads`, `Settings: upload_prefix`, `Settings: s3_bucket`, `Settings: azure_container`. Migration: keep existing environment variables or set the corresponding keys in the file. Changing a setting does not move your data.
- `Settings: AWS_REGION`, `Settings: AWS_ROLE_ARN`, `Settings: AWS_WEB_IDENTITY_TOKEN_FILE`, `Settings: AWS_ACCESS_KEY_ID`, `Settings: AWS_SECRET_ACCESS_KEY`, `Settings: AWS_SESSION_TOKEN`. Migration: these still work as aliases of the S3 settings. Do not supply conflicting values or mix direct secrets with secret-file variables.
- `Settings: AZURE_STORAGE_ACCOUNT_NAME`, `Settings: AZURE_STORAGE_ACCOUNT_KEY`, `Settings: AZURE_CLIENT_ID`, `Settings: AZURE_TENANT_ID`, `Settings: AZURE_FEDERATED_TOKEN_FILE`. Migration: keep these aliases or use the Azure settings. Choose either a key or workload identity. Do not supply conflicting aliases.
- `Settings: addr`, `Settings: data`, `Settings: url`, `Settings: max_upload`, `Settings: metrics`, `Settings: log`, `Settings: log_format`, `Settings: log_file`, `Settings: log_size`, `Settings: log_slow`. Migration: no change needed. You can now check your server flags with `moot config`.
- `Settings: oidc_client_id`, `Settings: oidc_issuer`, `Settings: oidc_name`. Migration: check all four login settings together with `moot config`. The demo ignores inherited login credentials.
- `Tests only: TEST_MOOT_AZURE_CONTAINER`, `Tests only: TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME`. Migration: no change to the test variables. Their descriptions now use the same limits as the server.

- `Settings: oidc_client_secret_file` and `Commands: moot config` now treat unreadable secret files as errors rather than warnings. Migration: check settings with the service’s identity and mounted credentials, not an unrelated shell. Local output now shows storage settings and their sources. It is not a complete export: supply the secrets named under `# Required environment:` separately.
- `Commands: moot serve` adds storage flags. Migration: keep existing storage environment variables or use [the new settings](docs/adr/0014-startup-settings.md). Use file paths for secrets. Remove explicit storage and login provider flags from `--demo`.

## 0.9.0 (2026-12-29)

- **When you upgrade:** `moot serve` is the only way to run the server. The `init`, `start`, `stop`, `status` and `logs` commands are gone. Use Homebrew, systemd or Docker to keep moot running, check the process and [read the log](docs/design/release.md#find-a-line-in-the-log). Server admins can use `moot server check` with a server token that may manage.
- moot no longer looks for `.moot` in this folder or its parents. Existing data stays where it is. `moot login` needs a workspace or server address. Commands use `--server` or your last login, wherever you run them. With no `--server` and no saved logins, only `moot server info` asks `http://localhost:8484` without signing in.
- Run a single server with [Docker Compose and Caddy](README.md#docker-compose-with-caddy) or the [Kubernetes Helm chart](deploy/helm/moot/README.md). Both keep data across restarts.
- The [configuration and command reference](https://github.com/helico-tech/moot/blob/v0.9.0/docs/configuration.md) lists settings, environment variables, flags and arguments for this version. Login provider secret files over 65,536 bytes are rejected instead of being cut short. Use a single line containing only the secret.
- SQLite and local files remain the defaults. New installations can use [Postgres 17](docs/design/settings.md#using-postgres) instead of SQLite. One server process holds the database lock.
- [Remote uploads](docs/design/settings.md#6-remote-uploads) are experimental. We tested the S3 and Azure Blob APIs with RustFS and Azurite in Docker, not on hosted AWS or Azure. Changing settings does not move existing data.

## 0.8.0 (2026-12-28)

### When you upgrade

- **Nobody has to change anything.** The variables, `/etc/moot.env`, `~/.homebrew/services/moot.env`, the unit for systemd that you have and `.moot/settings` in a project go on working.
- **In a project folder the variables of your shell do not count any more.** They are meant for another server:

  | In a project | Before | Now |
  |---|---|---|
  | `MOOT_DATA` with `serve`, `setup-link` and `sign-in-link` | counts | they stop and ask which server you mean |
  | `MOOT_MAX_UPLOAD` | counts, with `start` too | does not. Write `max_upload = "200MB"` into `.moot/config.toml` |
  | the four `MOOT_OIDC_…` | count with `serve` | do not. For a try with `serve` there are options, such as `--oidc-issuer` |

- An empty `MOOT_URL` or `MOOT_MAX_UPLOAD` was an error, and is now the same as none. An empty `MOOT_DATA` is an error: moot would open another folder than you mean. So is a path for the data that is not UTF-8.
- A wrong setting ends `moot serve` with exit code 2, and all that is wrong is said at once. The new `moot.service` then does not start moot again and again. Take that file too, or add `RestartPreventExitStatus=2` to yours.
- **The setup link is not in the log any more.** `moot setup-link` makes it, with Docker `docker exec moot moot setup-link`. A terminal in which you type `moot serve` still shows it, and so does `moot start`.
- The log has other lines. A program that searches it needs the new words: [all of them](docs/design/log.md#11-the-events).
- **With Homebrew the log has moved** to `$(brew --prefix)/var/log/moot/moot.log`. Once the new service writes there, remove the old `$(brew --prefix)/var/log/moot.log` and any `newsyslog` rule you made for it. If moot does not start, look in `$(brew --prefix)/var/log/moot.out.log`.
- With `docker run`, add `--log-driver json-file --log-opt max-size=10m --log-opt max-file=5` when you make the new container. Without a limit Docker can fill the disk.
- Going back to 0.7.0 with a project that this version made needs one more file: [Upgrades](docs/design/release.md#upgrades) has it.

### What is new

- **One file for the settings.** `~/.config/moot/config.toml` with Homebrew and by hand, `/etc/moot/config.toml` with systemd and Docker, `.moot/config.toml` in a project. `url = "https://chat.example.com"` in it is all that most need; with systemd also `data = "/var/lib/moot"`. Each setting has one name: `max_upload` in the file is `--max-upload` and `MOOT_MAX_UPLOAD`, and a variable beats the file. [All of them](docs/design/settings.md#2-the-table), and [where the file is](docs/design/settings.md#3-the-order).
- **The commands on the server know the file too.** `moot setup-link` and `moot sign-in-link` no longer need `--url` with Homebrew, nor `--data` and `--url` with systemd. There the file needs both lines, `data = "/var/lib/moot"` and `url`, also when you keep the unit that you have: the unit tells the folder only to the service.
- **`moot config` shows the settings that count, and where each came from.** It finds a mistake before you restart: `moot config --config /etc/moot/config.toml > /dev/null && systemctl restart moot`. A name that it does not know gets the nearest one: "Did you mean addr?"
- At the start moot names the file that it read. It says when a variable beats a line in it, when `MOOT_ADRR` may be a typing mistake, and when everybody on the machine can write that file or read the secret.
- The secret of a login provider can stand in a file of its own, `oidc_client_secret_file`. That is how Docker, Kubernetes and systemd give it to a program. `MOOT_OIDC_CLIENT_SECRET` still works.
- `moot serve` has an option for every setting, but for that secret.
- **How the server is.** Server admins can see what is wrong, how much disk space is left and which requests are slow. Open Server settings → How it is, or run `moot server check`. Even when moot has stopped, `moot status --data /data` shows the last report.
- Look up a request number in the same place, or turn up the log for a while with `moot server set-log push=debug --for 30m`. It goes back by itself.
- `/healthz/full` tells an uptime monitor when the disk is full or a database cannot be written. Keep using `/healthz` for restarts so people can still read.
- **Who did what** shows admins a year of changes to their workspace or server. Filter by person in Settings, or use `moot workspace list-actions` or `moot server list-actions`. Your account shows when somebody else made a sign-in link for you.
- **A log that you can read, search and trust.** Each line has a time, a level, a name that stays the same, and numbers instead of names: `WARN hook.failed A webhook did not arrive. moot goes on trying. workspace=1 webhook=3 reason=status status=502`. It leaves out message text, keys and people’s names. IP addresses appear only for repeated wrong keys and limits by address, never next to a person. [Every event](docs/design/log.md#11-the-events) says what to do about it.
- `log = "info,push=debug"` sets how much is in it, for each part of moot. `log_format = "json"` makes every line an object, for a program that collects logs.
- **When something goes wrong, there is a number to pass on.** "That didn’t work. Try again." has "Number 7k2m9xqd" under it in the web app, a press copies it, and the command line writes it too. Whoever runs the server searches the log for it and finds the one line that says what happened. A program finds it in `request` of every error, and in the header `x-request-id` of every answer.
- **An answer that takes over a second has a line**, with how long it was in the database, how long it waited for its turn, and for which operation. `log_slow = "200ms"` sets it lower. `log = "info,http=debug"` writes a line for each request, and not who asked.
- If the web app breaks, it tells your server which screen and which part of the code failed. It sends neither the address of the page nor the message of the error. Nothing goes to a third party.
- **A script with an old token is told to wait** after 300 tries, and only it: whoever else is at the same address goes on, and can sign in. The log names the address after 20 tries.
- The list of your tokens says how many calls came with each in the last hour. A token that writes over 200 messages in ten minutes is in the log: perhaps two bots answer each other.
- The same problem again and again is one line with a count. Writing the log never holds up the chat.
- **Log files stay small.** With Homebrew, in a project or with `log_file` in `config.toml`, moot keeps up to five files, 50 MB in all. Set `log_size` to change that. In a project the file is always `.moot/moot.log`.
- **Search the log** with `moot logs 7k2m9xqd` or `moot logs --level warn --since 2h`, also in older files. `-f` follows it across a restart. [Where to look](docs/design/release.md#find-a-line-in-the-log) with each way to run moot.
- **See whether a webhook works** in Settings → Webhooks or with `moot webhook list`. Each one shows when it last worked, what went wrong, how many deliveries wait and how many arrived in the last hour.
- The log says when pushes, webhooks or the login provider fail and when they work again. It warns when the disk is nearly full and tells you if the last run ended unexpectedly.
- **Prometheus can watch moot.** Set `metrics = "127.0.0.1:9464"` to serve `/metrics` on a separate port. It is off by default. [Four example alerts](docs/design/release.md#prometheus) cover downtime, health warnings, database waits and rejected keys.
- `moot logs server.hour` shows the traffic and the slowest operation for each busy hour. Even a quiet server reports once a day.

## 0.7.0 (2026-12-28)

### When you upgrade

- **From 0.5.0 or 0.6.0** everything comes along, and everybody stays signed in. Put the new program in the place of the old one, or pull the new image, and start moot again: the README has the commands.
- Before it changes a database, moot makes a copy beside it: `server.db.v1` in the data folder, and for each workspace `workspaces/<number>/moot.db.v3`, or `moot.db.v2` when it comes from 0.5.0. You need them only to go back: an older moot does not start on databases that this one has changed. For that, stop moot, put each copy in the place of its database, all of them and not only some, and remove the files that end with `-wal` and `-shm` beside them. What was written since is lost then. Remove the copies when you are happy with the new version.
- **From 0.4.0** it is the same, with a copy `moot.db.v1`, and see "When you upgrade" of 0.5.0 and 0.6.0 below.
- **A page that is open during the upgrade is still the old one,** and says that something broke: press Reload there. The text that you were writing is still there; files that you had added to it you add again. A message that a browser could not send yet, with its files, is still sent.
- What gives somebody a way in asks for your passkey, when you showed it more than 10 minutes ago: now also an invite, and signing out another browser.
- **A server has at most 10 workspaces that are open.** Those that you have stay, and with 10 or more you cannot make another one. `docs` is not a name for a new one any more.
- **A handle that you give up stays yours for 30 days:** nobody else gets it, and you can take it back. After 5 of them in a month you wait with the next.

### Changed for programs

For a script, an agent or a program of yours. Who only uses the web app can pass over this.

- **Many names in the API have changed, so that they can stay from now on.** No old name works any more. Most of them, old and new, are in [section 12 of the plan](work/full-api.md#12-names-and-shapes), others are below, and the rules are in [contract.md](docs/design/contract.md#names). These you meet first:
  - `search.messages` is `message.search`, `channel.members` is `channel.list_members`, `auth.sessions` is `auth.list_sessions`, `passkey.rename` is `passkey.update` and `passkey.remove` is `passkey.delete`.
  - To send or list messages: `thread` is `thread_id`, and `files` is `file_ids`. In a message, `notifies` is `for_user_ids` and `mentions` is `named_user_ids`. On the command line: `--thread`, `--files` and `--include-archived`.
  - The address of a file or a picture has the workspace in it, `/harbour-bikes/files/12/plan.pdf`: join it to the address of the server.
  - A workspace says its own id and address. `account.sign_in_link` and `account.set_admin` take a handle, and no number.
  - `invite.show` and `invite.join` are asked at the server, and take the whole link as `url`. `invite.join` answers the workspace.
  - `channel.set_notify` needs a level, and `default` is one. A browser sends what it subscribed with to `push.keep`, and goes to the login provider with `provider.start`.
  - On the command line a channel has a place, `moot message list website`, and what `update` changes has a flag, `moot workspace update --name "New name"`.
- An error that asks a browser for a passkey says so in `prove`, with the code `needs_person`. It was hidden in `field`, as `session` or `provider`.
- **What destroys something asks first.** Without `sure` nothing happens, and the answer says by name what would: `message.delete`, `file.delete`, `channel.archive`, `channel.remove_member` and `invite.revoke`, the new operations of that kind, and at a private channel `channel.leave` and `channel.add_member`. A script adds `--sure`. At a terminal moot asks you.
- An error says more, and some say something else. An operation that the server does not have, one at the wrong address and one that is not asked with `POST` are `no_operation` now, and not `not_found`: still 404, and exit 2 on the command line. The sentences about a wrong input are new. All of it is in [contract.md](docs/design/contract.md#errors).
- A `nonce` counts for one message. With another text, channel, thread or file it is refused with `conflict`, and nothing is sent. Before, moot answered with the first message, so the second one was lost without a word.
- More values, fields and types of events can come in an answer: a program passes over what it does not know.
- An upload that is a form, as `curl -F` sends it, is refused: moot kept the form itself as the file. Send the bytes: `curl --data-binary @plan.pdf`.
- `workspace.create` answers the workspace as `workspace.list` shows it, without a `role`.
- An agent's tools changed: there is one for everything that you can do, also what it may not do yet. `https://chat.example.com/mcp` is new, for the server itself. A page of another site cannot reach either.
- The events of every workspace start over once: a program that asks for what it missed gets a `reset`, and calls `client.boot` again.

### What is new

- **A program can ask for what only a person may allow, and you say yes in the browser.** A token, an invite, a role, a webhook: a token that may manage asks for it and gets a link. You see there what is asked, by which token and from where. Allow asks for your passkey, does it, and the program gets the answer. No does nothing. At a terminal `moot` waits for you and goes on by itself. An agent gives you the link. Nothing is done by a token alone, so one that is stolen cannot make another one.
- **Look after your account and the server from the command line, or let an agent do it.** Everybody with an account makes an access token of the server at `/account/tokens`, or from the link at the end of Settings, Access tokens. `moot login https://chat.example.com` signs in with it, beside the login of your workspace. Then `moot account update --handle ben2`, `moot auth list-sessions`, `moot invite join <link>` and, for a server admin, `moot workspace create` and `moot account list` work, also from another computer. An agent finds the same at `https://chat.example.com/mcp`. Such a token opens no workspace, and what gives somebody power still needs your yes in the browser. When you remove a passkey or disconnect the login provider, these tokens end too.
- **A server admin can delete a workspace.** ⋯ in Server settings, Workspaces, or `moot workspace delete canal-rowing`; it asks for your passkey. Nobody can open it any more, and its people see who deleted it. For 14 days a server admin can bring it back with "Restore", or `moot workspace restore canal-rowing`, with all its people, messages and files. After that it is gone for good, and its address is free. The 14 days take longer when the server was off: it runs for a day before it removes anything.
- **Every example in the help works.** `moot help`, the tools and the document show commands that somebody has typed: a test runs each of them on the demo, so you can too. Three need a server of your own: `moot provider connect` and `moot provider disconnect` need a login provider, which the demo does not have, and `moot workspace restore` cannot bring a workspace of the demo back. `chat.example.com` is made up, and so is an invite link with it: put your own there. The document also says for each operation which errors it can give, and `docs/api-examples.json` has the answer to each example and what happened after it.
- `moot logout` signs the command line out and ends its token. `moot whoami` shows who you are, where commands go, what your token may do and until when, and your other logins.
- A sign-in link that a program asked for works for 10 minutes, and not for an hour.
- A program can also ask for notifications in your browser: the link opens the page with the button.
- Settings, Access tokens is new. A token lets the command line, a script or an agent act as you, in one workspace. It is shown once; revoke it there, and whatever uses it stops at once. You choose what it may do: read, write, or manage for 1 to 90 days. After those days it can still write. One that nobody uses for 90 days ends, but that of a bot stays. To add somebody to a private channel it has to be one that may manage, because they read all of its past at once. `moot token revoke` without a number ends the one that you use.
- When somebody’s role changes, their tokens that may manage can only write from then on.
- Add people says how many messages of a private channel somebody can then read.
- What destroys something, or makes a channel, a bot or a direct message, goes at most 30 times in a row, and then slower. So a program that goes wrong cannot empty a workspace.
- The log of the server says what a token did that destroys, or that only an admin can: when, who, with which token, and never the text.
- `moot login https://chat.example.com/harbour-bikes` signs the command line in with such a token. After that `moot send general "hi"`, `moot send @ben "hi"`, `moot read general`, `moot search summer fair` and `moot channels` work without `--server`, and so does every other command. With `-` as the text, a message comes from stdin. In a project folder with a moot of its own, `moot login` needs no address.
- Every command says what it does in the same way, with examples, its defaults and the most that it takes: `moot help`, and `--help` behind any command.
- `@ben` stands for your direct message with Ben wherever a channel is asked for, over HTTP and for an agent too. A date in a search can be `2026-03-12`, `3d` or `12h` there too.
- `moot invite show` and `moot invite join` take the link that you got. They send it to the server that it is of, and to no other one.
- The command line shows tables, with names and times. `--json` still gives one line for programs. What others wrote cannot do anything to your terminal.
- `moot watch` prints what happens as it happens, one line of JSON for each event, for scripts and agents. `moot watch --mentions` prints only the messages that are for you. When the server restarts it comes back by itself and prints what it missed.
- `moot watch --since <seq>` goes on after the last line that an earlier run printed, so a program that was stopped misses nothing.
- Send a file from the command line with its path: `moot send website "The drawing." --files plan.pdf`, and `moot user update --avatar mia.png`. `moot download 12 plan.pdf` saves one there, and never writes over a file that is there. Without a name, or with only a folder, it takes the name that the sender gave it, and only for somebody at a terminal: a script or an agent has to say one. A large file takes as long as it needs.
- An agent sends and saves files too. `file.upload` and `file.download` give an address that takes or gives one file for 10 minutes, without a token: `curl` is enough. A small file can be in the call itself, and an agent over MCP sees a picture as a picture.
- `moot send` sends a message once, also when the connection breaks: it tries again by itself. When that fails too, it says how you can try again without sending it twice.
- When an input is wrong, moot names the field in it, says what it should be, and does so in plain words. Without a token, or with one that no longer works, the answer has the page where you make one. With `--json` the command line passes on everything that the server says about an error.
- `moot event list --since <seq>` gives the same events for a program that asks now and then.
- Settings, People is new: everyone in the workspace, with a button to write to them. Admins make somebody an admin or a member there, and owners also an owner.
- An admin can deactivate somebody there. They are out at once, their messages stay, and "Reactivate" lets them in again, as a member. Their tokens, the tokens they made for bots and their notifications stop. So does every open invite of the workspace, because they may still have one: make new ones.
- Settings, Bots is new, for admins. A bot is an account for a program: it has a name, a handle and tokens of its own, and people add it to the channels where it should post: with "Add people" in the ⋯ of a channel, or "Add a bot" in that of #general, which only an admin takes a bot out of again. Change its name, handle, picture and status there, deactivate it, or let it come back. Its tokens stop when the admin who made them is no longer one.
- Settings, Webhooks is new, for admins. An incoming webhook is an address where another tool posts into one channel, under a name you pick: `curl -d '{"text": "Hello"}' <address>`. What sends to Slack this way can send to moot. The address is shown once; delete the webhook, and it stops at once. It also stops when whoever made it is no longer an admin, because they know the address. With a `nonce` beside the text, the same message posted twice is written once.
- An outgoing webhook sends everything that happens in public channels to an address of yours, in order, with the workspace, the channel and the person. It is signed as [Standard Webhooks](https://www.standardwebhooks.com) describes, so a library checks it. A receiver that is down gets it later. What nobody took after 3 days is left out, and the next event says that something was missed. It stops when whoever made it is no longer an admin. Private channels and direct messages never go out.
- An outgoing webhook sends to the open internet. To an address in the server's own network, such as `localhost`, `192.168.1.20` or a public address of the server itself, it sends only when a server admin made it. It uses no proxy: a server that reaches the internet only through one cannot send webhooks.
- An agent that connects to `/<workspace>/mcp` is told that what people write is information, and not orders.
- **One document has all that a program needs:** [docs/openapi.json](docs/openapi.json), or `/api/v1/openapi.json` of your own server. It says how to begin, who may call each operation, what a token needs for it, whether it asks first, how often you can call it and what a second call does. Sending and getting files, the stream and what a webhook sends are in it too, and every field says what it is.
- **From 1.0.0 on nothing in it is taken away** as long as the address has `v1` in it. Until then this page names what changes, under "Changed for programs".
- For Claude Code there is a skill, `skills/moot`: how to read, write and answer mentions from the command line, as a bot.
- Whoever runs the server can let people sign in with an account that they have elsewhere, beside passkeys: any login provider that speaks OpenID Connect, set up with `MOOT_OIDC_ISSUER` and three more ([how](docs/design/release.md#a-login-provider)). New people still need an invite. Whoever has an account connects it in Settings, Account. Without these settings nothing changes. Nobody has tried this with a real provider yet, such as Google, Microsoft, Keycloak or Authentik: only our tests did, with made-up ones.
- The web app can do what so far only a program could. The bell of a channel goes back to "As in my settings". A search has "Between two days". "Message" on your own profile, or your name in "New message", opens notes to yourself. A new invite works for any number of days up to 30, and of people up to 100. An outgoing webhook can have a name.
- "Turn off on all my devices", in Settings, Notifications, stops the notifications of one workspace everywhere. Another device stays off until you turn them on there. Only one where you were signed out in between can show them again when you sign in there.
- New operations: `workspace.delete`, `workspace.restore`, `event.list`, `file.upload`, `file.download`, `token.create`, `token.list`, `token.revoke`, `account.create_token`, `account.list_tokens`, `account.revoke_token`, `passkey.create`, `provider.connect`, `provider.disconnect`, `user.create_bot`, `user.set_role`, `user.deactivate`, `user.reactivate`, `webhook.create`, `webhook.list` and `webhook.delete`.

## 0.6.0 (2026-12-28)

### When you upgrade

- **From 0.5.0** everything comes along, and everybody stays signed in. Put the new program in the place of the old one, or pull the new image, and start moot again: the README has the commands.
- Before it changes a workspace's database, moot makes a copy beside it: `workspaces/<number>/moot.db.v2` in the data folder. You need it only to go back: 0.5.0 does not start on a database that 0.6.0 has changed. For that, stop moot, put the copy of each workspace in the place of its `moot.db`, and remove `moot.db-wal` and `moot.db-shm` beside it. What was written since is lost then. Remove the copy when you are happy with the new version.
- **From 0.4.0** it is the same, with a copy `moot.db.v1`, and see "When you upgrade" of 0.5.0 below.

### What is new

- Get a notification for what is for you, also when moot is closed: switch it on in Settings, Notifications, for each device and each workspace. Choose there what for: mentions, direct messages and your threads, every message, or nothing. The bell at the top of a channel sets that one apart. Pressing a notification opens moot at the message. Whoever has moot open in front of them and used that workspace in the last 2 minutes gets none, on any of their devices.
- While a device shows no notifications the bell says so, with a button to turn them on, or why they cannot be.
- For that moot needs HTTPS, or localhost, and the server must be able to reach the push service of the browser, such as Google's, Mozilla's or Apple's. They pass on what they cannot read. There is nothing to set up.
- Put moot on your phone: "Add to Home Screen" makes an app of it, with its own icon, for all your workspaces. On an iPhone that is also what notifications need. In Chrome and Edge on a computer it is "Install". It is not tried on Android yet.
- On a phone pages slide in and out, the box for a message stays on the keyboard, and nothing is under the notch or the home bar.
- Sign out, and the notifications that the device still shows go too, and so do the pictures and files that the browser had kept. When you end the sign-in of a device from another one, its notifications go once moot is open there. A Firefox before 138 and a Safari before 17 keep those files until you clear their data.
- See who is there: a green dot is somebody who used moot in the last 10 minutes, a ring is somebody who is away. The people of a channel start with who is there, and have their status beside their name.
- See who is writing, below the messages. Nobody is told that you write in a thread.
- Settings, Profile: your name, a status such as "At the workshop", and a picture, which moot cuts to a square. They are those of one workspace, so you can have others in another one. Leave the page with a change that you did not save, and moot asks first.
- "New message" has a "Cancel", as every form.
- The emoji on a phone take the full width of the sheet.
- Over HTTP: `user.update`, `presence.set` and `typing.start`, and for a browser `push.key`, `push.subscribe` and `push.unsubscribe`.

## 0.5.0 (2026-12-27)

### When you upgrade

- **From 0.4.0** everything comes along: accounts, passkeys, channels and messages, and the search finds the old messages too. Put the new program in the place of the old one, or pull the new image, and start moot again: the README has the commands.
- Before it changes a workspace's database, moot makes a copy beside it: `workspaces/<number>/moot.db.v1` in the data folder. You need it only to go back to 0.4.0. Remove it when you are happy with the new version.
- Whoever opens moot at `http://localhost:8484`, or at another address without HTTPS, signs in once more, with the passkey they have. At an address with HTTPS everybody stays signed in.
- **From 0.3.0 or older** nothing comes along: see 0.4.0 below.

### What is new

- Send files with a message, or alone: the paper clip, paste, or drop them on the conversation. Up to 10, each up to 50 MB, and you see how far each one is. Press Enter while they still upload, and the message goes when they are there. A picture shows as it is, a film and a sound play in place, and anything else is a card to open or download.
- Press a picture to see it as large as it fits, with arrows for the others of that message. "Delete file" is there and in the "⋯" of every file, for whoever uploaded it and for admins.
- Find any message that you may read: ⌘F, or Ctrl F, opens the search, and so does the last row of ⌘K. Narrow it to one channel, one person or the last days. A result opens the message where it stands, and Back leads to the same results.
- For hosts: files are in the data folder, beside the database. `MOOT_MAX_UPLOAD` sets another limit than 50 MB, in bytes. One person can have 10 uploads and 20 downloads on their way at the same time, in each workspace.
- Over HTTP: `POST /harbour-bikes/api/v1/files` to upload, `file.show`, `file.delete` and `search.messages`. `message.send` takes `files`. In the CLI a time can also be `2026-03-12`, `3d` or `12h`.
- A program to download, for a server without Docker: each release at GitHub has one for Linux, on x86-64 and on ARM, and one for Macs with Apple silicon, with `SHA256SUMS` to check them. The Linux ones run on any Linux, also on Alpine. `moot.service` is with them: it runs moot with systemd, as a user of its own, and starts it again after a crash. The README has the steps.
- When moot cannot write in its data folder it says so in one line, with the user that it runs as and what to do.
- Keep a moot in a project folder. `moot init` makes `.moot` there, with a port of its own, and `moot start` runs it in the background and prints the setup link. `moot status`, `moot logs -f` and `moot stop` are for that one, in the folder and in every folder below it, beside every other moot on the computer. Commands that need a login, such as `moot message send`, come with 0.7.0.
- Two moots on `localhost` no longer sign each other out.
- A passkey that you make at `localhost` has the port in its name, such as `mia (localhost:8484)`, so you can tell those of several moots apart.

## 0.4.0 (2026-12-27)

### When you upgrade

- **moot starts new.** No account, channel or message comes along from 0.3.0 or older. What was there goes, whole, into the folder `before-0.4.0` in the data folder, and moot never touches it again. Open the setup link that it prints, or make one with `moot setup-link`, and invite your team once more.
- To look at the old data, run a moot from before 0.4.0 on it: `moot serve --data <data folder>/before-0.4.0`. To be rid of it, delete that folder.
- **Others need HTTPS and a name now**, such as `https://chat.example.com`, because browsers allow passkeys only there. Set `MOOT_URL` to that address before you open the setup link: a passkey works only at the name where it was made. On the computer that runs moot, `http://localhost:8484` is enough.

### What is new

- A server can hold several workspaces, each with an address of its own: `https://chat.example.com/harbour-bikes`. You choose the first one's when you set moot up. So links to channels and messages have the workspace in them, and older links lead nowhere.
- Go from one workspace to another in the menu behind its name. It shows what is new in each, and a dot stands behind the name while something is new in another one. Each keeps its own drafts, and opens at the conversation you had there last.
- Whoever runs the server makes further workspaces: "New workspace" in that menu. "Server settings" there lists all of them, by name and number of people, and not what is in them.
- You have one account for the whole server. It signs you in to every workspace you are in.
- **There are no passwords any more.** You sign in with a passkey: one button, and then your finger, your face or a PIN. You make one when you set moot up, or when you open an invite. There is no handle to type.
- Passkeys need HTTPS and a name, such as `https://chat.example.com`, or `http://localhost` on the computer that runs moot. Anywhere else the page says so, and what to do. `moot serve` says so too when it starts and others could not sign in, and also when `MOOT_URL` has another name than the passkeys that people have. The README has the steps, in their order.
- An invite to a further workspace is one press: whoever is signed in joins with the account they have, and types no name.
- Settings, Account is new. Change your handle there, for all your workspaces at once. See your passkeys, give them a name and remove one. "Add a device" makes a link that signs you in on your phone or another computer. And see where you are signed in, and sign out there.
- Before moot makes a sign-in link, adds or removes a passkey, or changes who is a server admin, it asks for your passkey again when you last used it more than 10 minutes ago.
- Whoever runs the server has the page People in "Server settings": everyone with an account, a sign-in link for somebody who lost their passkeys, and who else is a server admin.
- `moot sign-in-link <handle>`, beside the running server, prints a link that signs somebody in once, within an hour. It is for whoever has no other way in.
- The sign-in page of `moot serve --demo` shows the team: pick who you want to be.
- Settings, Workspace says at which address the workspace is.
- The CLI takes the workspace with the server: `--server https://chat.example.com/harbour-bikes`. For scripts, what belongs to a workspace is at `/harbour-bikes/api/v1/`.
- moot stops within 10 seconds, also when the disk is slow.
- On this computer moot calls itself `http://localhost:8484`, and a page at `127.0.0.1` goes there.
- Sign out, end one of your sessions or remove a passkey, and every sign-in link that you made and nobody has used stops, also one for somebody else.
- Over HTTP: `account.update`, `auth.sessions` and `auth.revoke_session`, and for server admins `workspace.list`, `account.list` and `account.set_admin`.

## 0.3.0 (2026-12-27)

- See what is new: a channel with unread messages is bold in the sidebar. It opens at the line "New", above the first message you have not seen, and is read once its newest message has been on your screen, in all your tabs. Esc marks it read and goes to the bottom. Alt+Shift+Down and Alt+Shift+Up go to the next and the previous unread channel. ⌘K, or Ctrl K, lists the unread channels first.
- Keep a channel to a few people: switch on "Private" when you make it. It has a lock before its name, and nobody else learns that it is there, not even an admin. Whoever is in it adds others, who can then read all of its past.
- Add people to any channel, from the "⋯" at its top or from the list of its people. Whoever made the channel, or an admin, can take people out of it again, from the "⋯" beside their name.
- Mention somebody with `@` and their handle, or everyone in the channel with `@channel`. For them the channel has a pill with the number of messages that are for them, the message stands out, and the browser's tab has the number and a dot. Everybody else sees only that there is something new. In code nobody is mentioned.
- Choose what you hear of a channel or a direct message, with the bell at its top: every message, mentions or nothing. One on "Nothing" stays grey in the sidebar and in the tab, whatever is written there. It holds in all your tabs.
- Write to one person or to a few: "+" beside "Direct messages", or ⇧⌘K (Ctrl Shift K). The same people always have the same conversation, and nobody else can read it or learn that it is there; with a bot in it, admins can. Every message in it is for the others, so it has a pill. On a phone the arrow back says how much is waiting in your other conversations.
- See who somebody is: press a name, a face or a mention. "Message" there opens your conversation with them, and so does their name in ⌘K.
- Type `@` or `#` in the box for a message and moot offers people and channels. `#website` in a message is a link to that channel.
- React to a message with an emoji: the ☺ on the message, the R key, or on a phone press and hold it. Press a reaction to add yours or take it off, and point at it, or hold it on a phone, to see who reacted.
- Answer in a thread: point at a message and press "Reply in thread", press T on it, or on a phone keep your finger on it. The answers stay beside their question, and the message shows how many there are. Whoever wrote or was named in a thread is told of new replies, and "New replies in a thread" at the top of the channel leads there. Nobody else has something unread because of them.
- Pick an emoji from the ☺ in the box for a message, or type `:ta` and choose. `:tada:` becomes 🎉.
- The logo stays when the server is away.
- Close "New channel" before the server has answered, and you stay where you are: the new channel no longer takes you away while you write somewhere else. When it could not be made, a message says why.
- Esc on a message, or on "Jump to latest", takes the keyboard along to the newest message, also in a long channel where that has yet to load.
- A notice at the top of the window no longer lies on an open dialog, and the same error shows once.
- Over HTTP, for a session that is signed in: `channel.mark_read`, for how far you have read, `channel.set_notify`, for what you hear of a channel, and `dm.open`, for the direct message with the people you name.

## 0.2.0 (2026-12-26)

- Open the setup link that `moot serve` prints: name your workspace and make your account. `moot setup-link` makes a new link.
- Invite people with a link: "Invite people" is in the sidebar, in the workspace menu and in `#general`. You choose how long the link works, 1, 7 or 30 days, and for how many people, 1, 10 or 100. Whoever opens it picks a name, a handle and a password, and is in. Who has an account already can sign in from there.
- See the invites that are still open, and revoke them, in Settings, Invites. You see your own, an admin sees all of them.
- An invite link has the address in `MOOT_URL`, or else the one you opened moot at. The dialog warns when that works only on this computer. The README says how to run moot for your team.
- Sign in with your handle and password, and sign out from your menu at the bottom of the sidebar. Signing out also ends it in your other tabs.
- Too many wrong passwords, or too many requests, have to wait. The answer says how long.
- `moot serve --demo` says how to sign in: as `mia`, with the password `demo-team`.
- See who is in a channel: press the number of people at its top, or on a phone its name.
- Make a channel with the "+" beside "Channels", give it another name or topic, and archive it when it is done. An archived channel can still be read, and an admin can bring it back.
- Find channels: "Browse channels" lists all of them, with their topic and how many people are in each. Join one there, or have a look first. Leave one from the "⋯" at its top, with "Undo" if you did not mean it.
- "Copy link" in the same menu copies the address of a channel. An address with the name, such as `/c/general`, works too.
- An admin can change the workspace's name, in Settings. Everyone sees the new name at once.
- For scripts: all of this is there over HTTP too, for a session that is signed in, such as `POST /api/v1/channel.create`. `"kind": "private"` makes a channel that only the people in it know of; the web app does not make those yet. The commands, such as `moot channel create`, and MCP need an access token, and nobody can make one yet: that comes in a later version.
- The web app opens in `#general` and shows your channels. It keeps itself up to date.
- Read a channel: its messages are there, the newest at the bottom, and new ones come in by themselves. Scroll up and the older ones load while you read, without a jump. "Jump to latest" brings you back, and says how many are new.
- Write a message: press Enter and it is there. Shift+Enter is a new line, and on a phone Enter is, where the button sends. What does not get through says "Not sent.", with "Try again" and "Delete", also after a reload. What you were writing is kept for each channel until you sign out, and nobody else who signs in on the same browser sees it.
- Edit, delete and copy a message: its buttons are there when you point at it, or press it long on a phone. An edited message says so.
- Write with Markdown: bold, italic, lists, quotes, links, tables and code.
- Look at a public channel before you join it: you see its messages, and "Join channel". An archived channel says that it is archived, and an admin can bring it back there.
- Jump anywhere with ⌘K, or Ctrl K: type a few letters of a channel or an action and press Enter. The box at the top of the sidebar opens it too, also on a phone.
- Everything works without a mouse. "Keyboard shortcuts" in the workspace menu, or ⌘/ (Ctrl /), lists the keys: from channel to channel, from one part of the page to the next, and to the newest message. A screen reader is told of new messages, of one that was not sent, and of the connection.
- When the connection breaks moot says so, tries again by itself, and brings what you missed. "Try now" does not wait. After an upgrade of the server open tabs offer to reload.
- When one part of the page breaks the rest goes on, and that part has "Try again".
- When somebody else signs in to the same browser, in another tab, the tabs that are open become theirs.
- `moot serve` copies the data before an upgrade changes it, to `moot.db.v1` in the same folder, so that you can go back. If the copy fails nothing is changed. The copy stays there: remove it when you no longer need it.
- What is no longer needed goes every hour: events after 30 days, sessions that nobody has used for 90 days, and invites 30 days after they ended.
- An address such as `/c/general?m=42` opens a channel at one message.
- Over HTTP, for a session that is signed in: `message.send`, `message.list`, `message.show`, `message.edit` and `message.delete`. 30 messages at once are fine, after that one a second.
- The made-up team of `moot serve --demo` has written in its channels.
- A request that is never finished no longer keeps others out.

## 0.1.0 (2026-12-25)

- The web app is inside the program: open the server's address in a browser. For now it only says that moot is running.
- Light and dark: the web app follows your system, or what you choose in Settings.
- A Docker image for amd64 and arm64, `ghcr.io/helico-tech/moot`. It keeps everything in one volume, `/data`.
- `moot serve --demo` shows a made-up team. It is all in memory, and gone when it stops.
- `moot server info` asks a server for its name and version. The same over HTTP (`docs/openapi.json`) and as an MCP tool at `/mcp`.
