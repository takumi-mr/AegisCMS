# Running Several AegisCMS Instances on Kubernetes

An example of serving one site from several AegisCMS Pods on Kubernetes (k3s and others). It applies the requirements of [Running several instances](../../docs/scaling.md): a shared database, Redis and S3-compatible storage, with the Pods behind one Ingress.

This is a different setup from [`deploy/caddy/`](../caddy/README.md), which runs several **sites** on one server with Docker Compose and Caddy. Use this one when you want more than one instance of the same site, for availability or load.

```text
                       ┌─ aegis Pod 1 ─┐     ┌─ PostgreSQL / MySQL  (yours)
 Ingress (HTTPS) ──────┼─ aegis Pod 2 ─┼─────┼─ Redis               (redis.yaml, or yours)
                       └─ aegis Pod 3 ─┘     └─ S3-compatible bucket (yours)
```

## Files

| File                  | Description                                                                                                                                 |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `kustomization.yaml`  | What to apply, the image version, and the ConfigMap made from `aegis.toml`                                                                  |
| `aegis.toml`          | The configuration every Pod shares: PostgreSQL, Redis, S3, and the client address behind the Ingress. Secrets are read from the environment |
| `secret.example.yaml` | The Secret with the database URL, the Redis URL and the S3 keys. Copy it to `secret.yaml` (not tracked by Git)                              |
| `deployment.yaml`     | 3 Pods, stopped together before a new version starts, with probes and a restricted security context                                         |
| `service.yaml`        | The Service in front of the Pods, and an empty one that blocks the internal paths                                                           |
| `ingress.yaml`        | The way in from outside. Change the host and the TLS settings                                                                               |
| `pdb.yaml`            | Stops at most one Pod at a time while a node is drained                                                                                     |
| `redis.yaml`          | A single Redis for trying this out. Remove it from `kustomization.yaml` to use your own                                                     |

## What You Need

- A Kubernetes cluster (k3s works) with an Ingress controller. k3s ships Traefik
- A PostgreSQL (or MySQL) database. It is not in this example, because the database should outlive the cluster
- An S3-compatible bucket (AWS S3, Cloudflare R2, MinIO and others). Do not make the whole bucket public: contact form attachments are in it too
- A DNS name for the Ingress, and a way to get a certificate (for example cert-manager)
- Redis. `redis.yaml` is enough to try this out; for production use a managed one, or one with replication, with persistence on and `maxmemory-policy noeviction` ([why](../../docs/scaling.md#1-required-setup))

## 1. Configure

1. Edit `aegis.toml`: the S3 bucket and endpoint, and `public_url_prefix` if the files are served from a CDN. For MySQL, change `backend` in `[database]` and put a `mysql://` URL in the Secret.
2. Edit `ingress.yaml`: the host, and the class and TLS settings for your cluster.
3. Make the Secret:

```bash
cp secret.example.yaml secret.yaml   # fill in the values
kubectl apply -f namespace.yaml
kubectl apply -f secret.yaml
```

4. In `kustomization.yaml`, set `newTag` to the version you deploy. **Every Pod must run the same version.**

## 2. Deploy

```bash
kubectl apply -k .
kubectl -n aegiscms get pods
```

The Pods run the database migrations when they start. On PostgreSQL and MySQL, Pods that start together prepare the tables one at a time.

Create the first administrator in any Pod (you are asked for a password):

```bash
kubectl -n aegiscms exec -it deploy/aegis -- aegis-server user add admin --role admin
```

`https://<host>/` is the site, and `https://<host>/admin/` is Admin Studio.

## 3. Operations

| What you want to do       | Command                                                                                                                                   |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Change the number of Pods | `kubectl -n aegiscms scale deploy/aegis --replicas=5` (the connections to PostgreSQL grow with it: see `max_connections` in `aegis.toml`) |
| View logs                 | `kubectl -n aegiscms logs deploy/aegis` shows one Pod. Use `-l app.kubernetes.io/name=aegis --prefix` for all of them                     |
| Change the configuration  | Edit `aegis.toml` and `kubectl apply -k .`. The ConfigMap name changes with the content, so the Pods are replaced                         |
| Restart                   | `kubectl -n aegiscms rollout restart deploy/aegis`                                                                                        |

**Upgrading:** take a [backup](../../docs/backup-restore.md), set the new `newTag`, and run `kubectl apply -k .`. The Deployment stops every Pod before starting the new ones (`strategy.type: Recreate`), as [the guide](../../docs/scaling.md#5-upgrades-and-backups) requires, so the site is down for the length of the start. Read [Updating](../../docs/upgrade.md) for version-specific steps.

**Themes and plugins:** those installed from Admin Studio or the store reach every Pod through the database. Ones you place by hand must be in the image or put on every Pod in the same way; build your own image on top of the public one for that ([the guide](../../docs/scaling.md#2-what-must-match-and-what-each-instance-keeps)).

## Notes

- **Probes**: they use `GET /health`, which only shows that the process answers. It says nothing about the database or Redis, so monitor those separately.
- **Internal paths**: `ingress.yaml` answers `/health`, `/api/v1/health` and `/metrics` from outside with 503, by sending them to a Service with no Pods. Probes and monitoring inside the cluster still reach them. They are in a second Ingress with a Traefik priority annotation, because Traefik gives the rule for `/` the same length as `/health` and an exact path alone did not win in a test with Traefik 3.3. Other controllers ignore the annotation. Check it with `curl -i https://<host>/health` after you deploy.
- **Metrics**: `/metrics` reports one Pod. Scrape every Pod (for example with Pod discovery in Prometheus) and aggregate ([Audit log](../../docs/audit.md)).
- **Client address**: `aegis.toml` sets `trust_forwarded_for = true` with `forwarded_for_hops = 1`, which is right when the Ingress controller is the only proxy in front of the Pods. If a load balancer sits in front of the Ingress and adds to `X-Forwarded-For`, raise the number to match, and keep the Pods unreachable except through the Ingress ([configuration reference, section 4](../../docs/configuration.md#4-operating-behind-a-reverse-proxy)).
- **Storage**: each Pod keeps its search index and unpacked packages in an `emptyDir` and rebuilds them when it starts, so nothing in the Pods needs to persist.
- **Clocks**: keep the nodes' clocks synchronized. The lock for sending notifications uses the time.
