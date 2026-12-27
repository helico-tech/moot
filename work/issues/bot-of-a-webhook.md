# Bots offers a token for the bot of a webhook, and the server refuses it

Found in M5-08, the first copy of the code that had both Bots (M5-06) and Webhooks (M5-07). Minor.

An incoming webhook has a bot of its own, under whose name it posts. Such a bot has no tokens (contract.md, section 4, `token.create`). Settings,
Bots shows it like any other, with "No tokens yet" and "New token". Who presses that and gives a name reads "A webhook’s bot has no
tokens."

See it: `moot serve --demo`, as Mia, Settings, Bots: "Workshop bot" is the bot of the webhook in `#deploys`. The picture `settings/bots` shows
it with two tokens, which cannot be.

**To decide:** leave these bots out of the page, or show the card with "Posts for a webhook" and a link to Webhooks in place of the tokens.
Either way the web app has to know which bots they are: nothing in `User` or `Webhook` says it today.
