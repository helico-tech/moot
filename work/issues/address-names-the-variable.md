# Where the address is wrong, moot names only the variable

Seen while M5.3-11 was built. Minor: what it says is still true.

Since 0.8.0 the address stands in `config.toml`, as `url`. Three sentences still name only the variable: the card "Passkeys do not work at this address"
in the web app, the error of the server with the same words ("Whoever runs it sets the address with MOOT_URL."), and the line of the log about HTTPS
("… and set MOOT_URL: …"). Somebody who has the file goes and looks for a variable that they do not have.

**To do:** say `url` in `config.toml` in all three, with the page that says where the file is. The words stand in ui.md 6, contract 6 and three tests too.
