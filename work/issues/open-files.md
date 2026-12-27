# As a Homebrew service moot can have 256 open files

**Found in** the review of M0 (R1-57), and left open by M1-01. **Pick up with** M6-03, the pages for a host.

macOS gives a service 256 open files. Every browser tab that is open holds one for its event stream, and so does every `moot watch`.
From 0.4.0 on each workspace holds about a dozen more (its database, the `-wal`, five connections), and the server's own database
as many: ten workspaces are 130.
Past about 240 of them moot takes no new connection, and nobody new gets in. A team of twenty with three tabs and a phone each is at 80.
What is new since M1-01: a request that is never finished holds its file for 10 seconds (headers) or 30 (body), and not for ever.
From 0.5.0 on a download holds two: the connection and the file. One that nobody reads ends after 60 seconds. There is no limit on
how many one person has at a time, so a member who opens a hundred of them again and again still keeps the others out.

**Do:** raise the limit. moot can do it itself at the start, up to the hard limit, with `setrlimit`: that is `unsafe`, so it needs a
library such as rustix (an ADR). Or the formula does it: a service in Homebrew takes no such setting today, so look again. On Linux and in Docker the limit
is far higher.

**Test:** `moot serve` under `ulimit -n 256`, 300 streams, and `/healthz` still answers. The same with 100 downloads that nobody reads.
