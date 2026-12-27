# `moot log @ben` does not show a direct message

**Found in** M5-04. Minor.

`moot send @ben "It is out."` writes to a person, and `moot log @ben` says that there is no such channel: `message.list` takes a channel, by name or id.
Whoever wants to read the answer has to find the id of the direct message with `moot channels --json`.

**Do:** let `moot log` open the direct message first, as `moot send` does. Not with somebody whom one has never written to: then reading would make a conversation.
