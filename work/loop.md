# The development loop

One line per release, from `just stats`. What the columns mean: a story is done when `progress.json` says so; tokens count each answer of a model once, with what it read
again from its cache; "pull request open" is the median time until it was merged; "escaped" counts issues with that label. How it is used: [README.md](README.md#improve-the-loop).

Goals: CI within 10 minutes and 8 of 10 runs green, under 100M tokens per story, under 80k context per call, a story merged on the day it starts, nothing escaped.

| Release | Stories done | CI, median | CI passed | Tokens | Tokens per story | Context per call | Pull request open | Escaped | What changes now |
|---|---|---|---|---|---|---|---|---|---|
| 0.11.0 on 2027-01-01, not released | 9 | 18 min; the newest 50 | 2 of 3 | 2.0B | 218M | 136k | - | - | CI side by side, `just check`, a push per story |
| 0.11.0 | 15 | 17 min | 16 of 45 | 2.3B | 152M | 138k | 29 min | 0 | A push runs the minimum on three machines instead of everything on 23. Cloudflare, Safari, the pictures and the installs run on request and before a release |
