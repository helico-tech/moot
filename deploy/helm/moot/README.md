# moot on Kubernetes

**This chart supports SQLite and local uploads only.** It runs one moot with both on the same
persistent disk at `/data`. Postgres, S3, Azure Blob Storage and workload identity are not supported
by the chart. Leave storage settings such as `database` and `uploads` out of `config`.

You need Helm, a storage class that provides a writable `ReadWriteOnce` disk, and a name with HTTPS
in front. **Do not use a network share** such as NFS or EFS. Choose the name before signing in:
passkeys belong to it.

## Install

With a Gateway called `public` in namespace `gateway` and its proxy pods in that same namespace:

```sh
helm install moot oci://ghcr.io/helico-tech/charts/moot --namespace moot --create-namespace \
  --set host=chat.example.com --set gateway.name=public --set gateway.namespace=gateway \
  --set networkPolicy.from=gateway --wait
kubectl -n moot exec moot-0 -- moot setup-link
```

Open the link to make your passkey and first workspace. A new setup link cancels the last one.
The link is not in the log. From a checkout, use `./deploy/helm/moot` instead of the `oci://` address.

The Gateway must allow HTTPRoutes from the `moot` namespace. For an Ingress instead, replace both
`gateway` options with `--set ingress.className=traefik`, using your controller's class. Its default
TLS certificate must cover `host`. With neither, bring your own proxy to the `moot` Service on port
8484. The chart does not issue certificates.

At the proxy, serve HTTPS, pass `Host` and `Origin` unchanged, set `X-Forwarded-Proto` and add the
visitor's address last in `X-Forwarded-For`. Allow uploads up to `max_upload` (50 MB by default),
WebSocket upgrades and at least 30 seconds of silence on an open socket.

**On a shared cluster**, set `networkPolicy.from` to the namespace where the proxy pods actually run,
including when you use an Ingress. Keep untrusted pods out of that namespace. With HTTPS configured,
moot trusts the last `X-Forwarded-For` address from private IPs for sign-in limits. A pod that can reach
port 8484 directly can give a false address. Check that the cluster enforces NetworkPolicy and that no
other policy grants access.

## Values

`host` is required. Set values with `--set` or put them in a file and use `-f team.yaml`.

| Value | What to set |
| --- | --- |
| `host` | The name people open, without `https://`, a port or a path. |
| `gateway.name`, `gateway.namespace` | The Gateway for an HTTPRoute. The namespace defaults to the release's. |
| `ingress.className` | The Ingress class instead of a Gateway. |
| `networkPolicy.from` | Namespace of the proxy pods. If set, only that namespace may reach port 8484 under this policy. Empty by default. |
| `metrics.enabled`, `metrics.from` | Off by default. To enable, set `true` and the namespace where Prometheus runs. |
| `storage.size`, `storage.className` | `5Gi` and the cluster's default class. Choose at install time. |
| `resources` | Kubernetes `requests` and `limits` for the container, empty by default. |
| `image` | Full image reference instead of `ghcr.io/helico-tech/moot` tagged with the chart's app version. |
| `config` | [Settings the chart accepts](https://github.com/helico-tech/moot/blob/main/docs/configuration.md#helm-config) as strings. `log_format` defaults to `json`. |
| `secretName` | An existing Secret in the same namespace. Its keys become files under `/run/secrets/moot`, mode `0440`. |

The chart mounts `/etc/moot/config.toml` from a read-only ConfigMap. It sets `url` from `host`
and, when enabled, `metrics` to `0.0.0.0:9464`. Don't put a second file at `/data/.config/moot/config.toml`:
the image sets `HOME=/data`, so moot would read that file instead. A change to the ConfigMap through
Helm restarts moot.

The image sets `MOOT_ADDR=0.0.0.0:8484` for the Service and `MOOT_DATA=/data` for the persistent disk.
These variables override the file. Don't put `url`, `metrics`, `addr` or `data` in `config`. Use strings
even for numbers.

`config.log` takes `error`, `warn`, `info` or `debug`, including per-part levels like `"info,push=debug"`.
Leave `config.log_file` unset for `kubectl logs`. To write to disk instead, use a `.log` file directly
under `/data` or `/data/logs`, such as `/data/logs/moot.log`. `config.log_size` limits all five log
files together, from `5MB` to `100GB` inclusive. Leave room for chat and uploads on the same disk.

### A login provider

Keep secrets out of Helm values. The pod runs as user and group 10001. `fsGroup: 10001` lets it
read the Secret mounted read-only at `/run/secrets/moot`. Create the Secret from the provider's
file, then add all four settings to your values file. Register `https://chat.example.com/oidc/callback`
with the provider.

```sh
kubectl -n moot create secret generic moot-login --from-file=oidc-secret=./oidc-secret
```

```yaml
secretName: moot-login
config:
  oidc_issuer: "https://id.example.com"
  oidc_client_id: "moot"
  oidc_client_secret_file: "/run/secrets/moot/oidc-secret"
  oidc_name: "Stroopwafel ID"
```

After changing just the Secret, run `kubectl -n moot rollout restart statefulset/moot`.

### Prometheus

Use a cluster that enforces NetworkPolicy. For example, with the proxy pods in `gateway` and
Prometheus in `monitoring`, add these values:

```yaml
networkPolicy:
  from: gateway
metrics:
  enabled: true
  from: monitoring
```

Scrape `http://moot.moot.svc:9464/metrics`. This port has no sign-in and is never in the route.
The policy allows port 9464 only from `metrics.from`. Without `networkPolicy.from`, it allows port
8484 from anywhere in the cluster. Other policies can grant more access; check them too.

## Look after it

```sh
curl -fsS https://chat.example.com/healthz
kubectl -n moot logs moot-0
kubectl -n moot exec moot-0 -- moot config
kubectl -n moot exec moot-0 -- moot sign-in-link daan
```

Run `config`, `setup-link` and `sign-in-link` in the moot container as shown. They share the server's
user, environment and mounts. Don't add `--data`: it skips the file with the public URL. `moot config`
checks the mounted settings and secret files offline, not the running process. The link commands use
the same SQLite database and public URL as the server. They don't need the login provider secret.

Replace `daan` with the handle of someone who lost their passkeys. Send the link only to that person.
It works once, for an hour. Restrict who can run commands in the pod: they can sign in as anyone.

To upgrade the install above, keep its values and allow time for database changes:

```sh
helm upgrade moot oci://ghcr.io/helico-tech/charts/moot -n moot --reuse-values --wait --timeout 65m
```

Add `-f team.yaml` to change settings. The startup probe checks `/healthz` every five seconds for up
to an hour. Chat is unavailable during the restart. Never scale up: only one process can serve the data.

`helm uninstall moot -n moot` keeps the claim `data-moot-0`. Reinstall with the same release name and
namespace to use it again. Deleting the namespace deletes the claim too. To make a copy, scale the
StatefulSet to zero, wait for the pod to stop, snapshot the whole volume with your storage provider,
then scale back to one. Protect the copy like the server itself.
