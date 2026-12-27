# A webhook can reach an address that moot cannot see as its own

**Found in** M5-21. **Pick up with** M6-03, the pages for a host.

An admin who is no server admin sends to the open internet only ([contract](../../docs/design/contract.md#where-it-may-send)). moot counts its
own addresses and those beside them as inside. It cannot see these, and takes them for the open internet:

- the public address of the router, when moot runs at home or in an office behind it. Some routers answer there to whoever is inside;
- the public address of the host, when moot runs in a container. A firewall in front of the host does not stand between the two;
- another network of the same company with public addresses of its own, which this one reaches through a tunnel.

The admin chooses the port and the path. They send moot's JSON and do not see the answer.

**Do:** say it in the pages for a host, with a firewall rule for who needs it. Perhaps also count the addresses that the host of `MOOT_URL`
leads to as inside. That refuses a receiver on the same machine behind the same proxy, unless a server admin makes the webhook.

**Test:** `hooks.rs`: `MOOT_URL` leads to an address, and an admin makes a webhook for it.
