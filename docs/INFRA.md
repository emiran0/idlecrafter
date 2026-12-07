# Infrastructure and Deployment

## 1. Environments

| Env | Where | URL | Mail |
|---|---|---|---|
| Local | Your Mac: `docker compose` (Postgres) + `cargo run -p api` | `http://localhost:8080` | `log` |
| Staging | Home Proxmox → Docker LXC, managed in Portainer | `https://<staging-host>.<tailnet>.ts.net` (Tailscale HTTPS, tailnet only) | `log` until SMTP is chosen |
| Prod | netcup VPS (2 vCPU, 4 GB RAM, 100 GB SSD) behind existing Caddy | `PUBLIC_BASE_URL` (domain pending, D20) | `smtp` (provider pending, D20) |

Until the domain and email are decided, **prod isn't opened publicly**. Everything up to and including staging works without them.

## 2. Containers

- `backend/Dockerfile`: multi-stage. A `rust` builder image with cargo-chef for cached dependency layers builds a release binary, which goes into `gcr.io/distroless/cc-debian12:nonroot`. Content and icons are copied to `/app/content`. The healthcheck is the binary's own `api healthcheck` subcommand (distroless has no curl).
- Runtime flags: `read_only: true`, `tmpfs: /tmp`, `security_opt: no-new-privileges`, `user: nonroot`, `mem_limit` (API 512 MB).
- Images are published to GHCR, tagged with the git SHA and the release tag.

## 3. Compose layout (`deploy/`)

```
deploy/
├── compose.local.yml      # postgres only (used by root docker-compose.yml)
├── compose.staging.yml    # api + postgres (+ caddy-less: Tailscale serve in front)
├── compose.prod.yml       # api + postgres, joins the existing caddy network
├── caddy/idlecrafter.caddy   # snippet to import into your existing Caddyfile
├── postgres/postgresql.conf  # tuned for 4 GB box
└── backup/                # pg_dump + restic scripts, systemd/cron examples
```

### Prod on the VPS
- `api` and `postgres` sit on an internal network. `api` also joins your existing Caddy network. **Postgres has no published ports.**
- Caddy snippet (activated once the domain exists):
  ```
  {$IDLECRAFTER_DOMAIN} {
      encode zstd gzip
      header Strict-Transport-Security "max-age=31536000; includeSubDomains"
      handle /assets/* {
          root * /srv/idlecrafter          # icons volume, read-only
          header Cache-Control "public, max-age=31536000, immutable"
          file_server
      }
      reverse_proxy api:8080
  }
  ```
  WebSocket upgrades pass through `reverse_proxy` automatically.
- `TRUSTED_PROXIES` is set to Caddy's container network CIDR.
- Postgres tuning for 4 GB (shared with Caddy and other containers): `shared_buffers=768MB`, `effective_cache_size=2GB`, `work_mem=8MB`, `maintenance_work_mem=128MB`, `max_connections=50`. The API pool uses about 20 connections.

### Staging on Proxmox
- Same images, separate database. Exposed only on the tailnet using `tailscale serve` (or a Tailscale sidecar container), which gives a valid HTTPS certificate on the `ts.net` name. Your iPhone on the tailnet can use the Staging build config.
- Deployed via a Portainer stack, with a webhook to redeploy.

## 4. CI/CD (GitHub Actions)

| Workflow | Trigger | Steps |
|---|---|---|
| `backend-ci` | PR + main | fmt, clippy, nextest (with a Postgres service), sqlx offline check, `content check`, openapi diff, `domain` line coverage ≥ 90 % (cargo-llvm-cov), cargo-deny, cargo-audit |
| `content-ci` | PR touching `content/`, the content or domain crate | `content check`, `content simulate` on the base and head commits with the before/after diff in the job summary (no write permission) |
| `ios-ci` | PR touching `ios/`, `openapi/`, `content/`, `backend/` or `.sqlx/` | newest Xcode on `macos-latest`; Postgres 17 from Homebrew and the API started with `ios/scripts/ui-backend.sh` (fast UI-test content, D45); `ios/scripts/test.sh` on an available iPhone simulator: app test plan plus every package's tests, including the live UI flows; then `ios/scripts/sync-strings.py --check`. The client is generated from the spec during the build. DerivedData is cached per Xcode version and package versions, `target/` by the Rust toolchain action, so warm runs only rebuild what changed |
| `security` | PR + weekly | gitleaks, Trivy image scan |
| `release` | tag `v*` | build and push the image to GHCR, deploy to staging (Portainer webhook over Tailscale via `tailscale/github-action`), smoke `/readyz`. Prod deploy needs **manual approval** (GitHub environment): SSH over Tailscale, `docker compose pull && up -d`, migrations run at API startup, smoke test, automatic rollback to the previous tag on failure |

Secrets live in GitHub environments (Tailscale OAuth client, Portainer webhook URL, SSH key). None are in the repo.

## 5. Backups and restore

- **Nightly** `pg_dump -Fc` on the VPS → restic repository on the home server over Tailscale (encrypted, keep 7 daily, 4 weekly and 6 monthly).
- **Optional later**: WAL archiving (e.g. pgBackRest) for point-in-time recovery once there are real players.
- **Monthly restore drill**: restore the latest backup into staging, run `api healthcheck` and a sanity query. Log the result in `deploy/backup/RESTORE_LOG.md`.
- The VPS provider's snapshots are an extra layer, not the main backup.

## 6. Monitoring

- Uptime Kuma on the home server watches prod `/healthz` and staging over the tailnet.
- Logs: JSON to stdout, collected by Loki/Promtail (or Grafana Alloy) on the home server over the tailnet.
- Metrics: the API's `/metrics` (internal listener) is scraped by Prometheus/Grafana on the home server over the tailnet. Panels: request rate and latency, error rate, DB pool, WS connections, settle duration.
- Alerts (Grafana → email or ntfy): API down, 5xx rate, disk over 80 %, backup job failed.

## 7. Pending: domain and email (D20)

Built so that connecting them is configuration only:
1. **Domain**: point DNS to the VPS, set `IDLECRAFTER_DOMAIN`, `PUBLIC_BASE_URL` and `ASSET_BASE_URL`, import the Caddy snippet, set `Prod.xcconfig`.
2. **Email**: set `MAILER=smtp` and the `SMTP_*` variables plus `MAIL_FROM`. Add SPF, DKIM and DMARC records for the sending domain. Send a test with `admin-cli mail test <address>`.
