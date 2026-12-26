# Railway and Render: a button each

**Found in** the plan for hosting, 26 December 2026. **Pick up** when somebody with an account there wants to try it: Render asks for a
card. Nobody on the project has one, so nothing of this was tried, and the deploy page does not name them.

What their documentation says, and what it would take:

Both run the released image, `ghcr.io/helico-tech/moot`, with a disk at `/data`, and give it a name with HTTPS. moot knows
neither of them: what differs is settings.

**One new setting**: `MOOT_CLIENT_IP_HEADER`, the name of the header in which the proxy puts the visitor's address, such as
`X-Real-IP`. With it moot takes the address from that header, on every connection, and looks at `X-Forwarded-For` no more. Without it
[contract 6](../../docs/design/contract.md) holds as before. Only set it when nobody can reach moot past the proxy. When a request has no such
header, or no address in it, the address of the connection counts. One name, one address: not a list of trusted networks, which
nobody can look up for a host like these.

| | Railway | Render |
|---|---|---|
| What we make | a template, in Railway's own editor. `deploy/railway/README.md` has each value, so it can be made again | `render.yaml` in the root of the repository: `runtime: image`, a disk of 1 GB |
| `MOOT_URL` | `https://${{RAILWAY_PUBLIC_DOMAIN}}` | from its own `RENDER_EXTERNAL_URL`, by a reference to itself |
| `PORT` | `8484` | `8484` |
| `MOOT_CLIENT_IP_HEADER` | `X-Real-IP` | find which header a visitor cannot forge |
| The disk belongs to root | `RAILWAY_RUN_UID=0` | find out |
| Health check | `/healthz` | `/healthz` |
| The setup link | in the log of the deployment | in the log |
| Asks for a card | no: a trial, then a free plan with 0.5 GB, which sleeps when nobody is there | yes: a disk needs a paid service |
| Upgrade | redeploy: the image is `latest` | redeploy |
| Backup | its own volume backups | its own daily snapshots, kept for 7 days; plus `moot backup` in its shell, if that works |

- Both stop the old copy before they start the new one, because there is a disk. moot is away for some seconds.
- **If a disk belongs to root and the host has no setting for it**, the image starts as root, gives `/data` to user 10001 and goes on as
  that user. Only then: today it never runs as root.
- A data folder that moot cannot write stops the start with one line that names the folder, the user that moot runs as, and what
  to do.
- **The name comes first.** A passkey belongs to a name. Whoever wants `chat.example.com` sets it up before they open the setup
  link: add the domain at the host, set `MOOT_URL` to it, redeploy. The steps on the page have this order.

**Test:** on the host, with the button: the setup link, a passkey, a second person, a stream for an hour, a file of 50 MB, a redeploy with
the data kept, and the limits per visitor, also when a visitor sends the header themselves.
