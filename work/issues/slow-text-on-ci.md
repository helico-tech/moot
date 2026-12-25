# The slowest text is near its limit on GitHub

**Found in** M1-10, in the CI run of M1-08.

`lib/markdown.test.tsx` gives each hostile text 500 ms. 8 000 characters of "``" with a line break and "`" took 501.9 ms on GitHub and failed the job;
the next run passed. On the owner's Mac it takes 111 ms, and every other text 15 ms or less. It makes about a thousand code blocks, each with its
button, so the time grows with the text and does not run away. A message like that also holds up the page of whoever reads it.

**Do:** show a text with very many code blocks as typed, as `tooMuch` in `lib/markdown.tsx` does for others.

**Test:** the row that is there takes about as long as its neighbours.
