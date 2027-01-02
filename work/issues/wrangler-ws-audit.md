# `npm audit` warns about Wrangler in the Worker package

Every build of an installation on Cloudflare prints "3 high severity vulnerabilities" (2 January 2027). They are in `ws`, which Wrangler 4.168.0
brings along through Miniflare. Only local development uses it, `npm run deploy` does not, and none of it is in the Worker. It does look bad to
who installs moot.

To do: go to Wrangler 4.177.0 or newer in `deploy/cloudflare/package.mjs`, make the lock again, and repeat the install and upgrade checks with a copy on
the old version.
