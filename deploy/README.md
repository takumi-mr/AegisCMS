# Deployment Examples

Ready-to-use setups for publishing AegisCMS. Pick the one that matches how you run it.

| Directory                             | What it sets up                                                                                                                      |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| [`caddy/`](caddy/README.md)           | One server with Docker Compose and Caddy (automatic HTTPS). One or several **sites**, each in its own container with SQLite          |
| [`kubernetes/`](kubernetes/README.md) | Several instances of **one** site on Kubernetes, for availability or load, with PostgreSQL or MySQL, Redis and S3-compatible storage |

If you are not sure, start with `caddy/`. Move to `kubernetes/` when one instance is not enough; the requirements are in [Running several instances](../docs/scaling.md).
