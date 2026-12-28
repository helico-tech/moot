# What nobody has tried by hand with Claude Code

**Found in** the review of 0.7.0.

The tools, the skill and the command line have tests that call them as a program does. The stories also ask for trials with Claude Code itself,
and the review found no record of these:

- M5-08, and mission 11 of [testing.md](../../docs/design/testing.md): with the skill and a bot's token, answer a mention, and find an old message with a search.
- M5-12: the same work with a token that may write and with one that may manage. It should tell its user when the token may not do something, and
  show what `sure` would hit before it uses it.
- M5-15: a text file of almost 40,000 characters over MCP with `inline`. It should come whole, and not as a file.

**Do:** try the three on a server of your own with `--demo` or a temporary folder, and write down in [M5.md](../design-review/M5.md) what
happened, with the version of Claude Code.
