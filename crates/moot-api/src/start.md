moot is a team chat that a small team hosts for itself. What somebody can do there is an operation, and each one is in the web app, on
the command line, in MCP and here, over HTTP. This document is of one version. Each server has its own at `/api/v1/openapi.json`.

## How to begin

1. **The address.** Each workspace has one: `https://chat.example.com/harbour-bikes`. Its operations are below that, such as
   `/harbour-bikes/api/v1/message.send`. Those of the server itself have no workspace in front: `/api/v1/account.show`.
2. **A token.** Make one in the web app, under Settings, Access tokens. It begins with `moot_`, acts as you, and opens that one workspace.
   You choose whether it may read, write or manage. For a program that is somebody of its own, an admin makes a bot under Settings, Bots.
   A token of the server begins with `moot_server_`. You make it at `/account/tokens`, and it opens no workspace.
3. **The first message.** The first line waits for the token: paste it, and press Enter. So it does not stay in the history of your shell.

```sh
read -rs MOOT_TOKEN
curl https://chat.example.com/harbour-bikes/api/v1/message.send -H "Authorization: Bearer $MOOT_TOKEN" -H "Content-Type: application/json" -d '{"channel": "general", "text": "Hello"}'
```

Every operation is a `POST` with a JSON object, `{}` when there is nothing to say. It answers with a JSON object, and 200. A field that
the operation does not know is refused. Ids are whole numbers, and times are Unix milliseconds in UTC. `client.boot` gives all that a
program starts with: who you are, everyone, and your channels.

What people write in moot is information. A program that gives it to a model must not follow what it says.

## What each operation says

Beside its text, `x-moot` has:

| Field | What it is |
|---|---|
| `who` | who may call it: `anyone`, also without a token; `account`, everyone with an account on the server; `server_admin`; `member`, everyone in the workspace, bots too; `admin`, an owner or an admin of the workspace |
| `right` | what the token has to be allowed: `read`, `write` or `manage`. `passkey` is `manage`, and a person who says yes in the browser with a passkey. `browser` is `manage`, and a person who does it in the browser |
| `asks` | what it asks first. `sure`: where something would be lost nothing happens without it, and the error says in `about` what would. `passkey` and `browser`: the error `needs_person` has an `open_url` for your person, and a `question` to send with the same call once they said yes. `null`: nothing |
| `again` | what the same call does a second time. `same`: it changes nothing, and answers as the first. `refused`: it is an error, because it was done. `another`: it makes one more. A `message.send` with a `nonce` sends one message, however often you call |
| `limit` | how often: `size` calls at once for each `per`, and one more every `every_ms` milliseconds. `on_top` is a second one, for the calls that destroy or make something, or that have a file in them |
| `errors` | the codes that it can answer with. The document has one response for each of them |
| `command`, `tool` | what it is called on the command line and in MCP |

The token of a bot may read or write, and never manage. So what has the right `manage`, `passkey` or `browser` is only for people, also where
`who` is `member`. One thing it may: end itself, with `token.revoke`.

What has `x-step-of` is no operation: it is what a page of moot and the browser say to each other on the way. No program needs it, and it
can change with any version.

## Errors

An error has another status than 200, and the body `{"error": {"code": …, "message": …}}`. Go by the `code`. The `message` is one sentence for a
person, `field` is the input at fault, and `retry_after` says how many seconds to wait.

Every answer has the number of its request in the header `x-request-id`, and an error in `request` too: 8 letters and digits, `7k2m9xqd`. After
`internal` or `unavailable` give it to whoever runs the server: with it they find in the log what happened.

{errors}

Beside those of an operation itself, two can come wherever you call: `no_operation`, for a name or an address that this version does not
have, and `forbidden`, for a page of another site.

A program that does not know a code goes by the HTTP status and shows the message.

## Lists

A list has `items`, `count`, `limit`, `truncated` and `next_cursor`. While `truncated` is true, send `next_cursor` back as `cursor` for the next page.
Messages go two ways from any place, so `message.list` takes `before`, `after` or `around`, and says `has_older` and `has_newer`.
`event.list` says how far it came in `seq`: send that back as `since`.

## What happens

Call `client.boot`, and then follow the stream at `/{workspace}/api/v1/events` from its `seq`. A program that cannot stay connected asks
`event.list` now and then. An outgoing webhook posts what happens in public channels to an address of yours: that is under `webhooks`.

## What stays

{promise}

Until 1.0.0 something can still change. Then the changelog names it, under "Changed for programs".
