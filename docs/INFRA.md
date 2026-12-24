# Infrastructure and Deployment

## 1. Environments

| Env | Where | URL | Mail |
|---|---|---|---|
| Local | Your Mac: `docker compose` (Postgres) + `cargo run -p api` | `http://localhost:8080` | `log` |
| Staging | Home Proxmox → Docker LXC (Portainer shows the stack as external) | `https://idlecrafter-staging.<tailnet>.ts.net` (Tailscale sidecar, tailnet only) | `log` |
| Prod | netcup VPS `rezflix-relay` (2 vCPU, 4 GB RAM, 100 GB SSD, x86_64) behind the existing Caddy container | `https://idlecrafter.rezflixtv.com` (temporary, D54) | `smtp` (Resend, D51) |

First-time setup and everyday operation: §10.

## 2. Containers

- `backend/Dockerfile` (build from the repo root): cargo-chef builder on Debian 13, runtime `distroless/cc-debian13:nonroot` (D53). Move both between Debian releases together, so the glibc matches. Content and icons are in `/app/content`, the operator CLI is `/app/admin-cli`, and the healthcheck is the binary's own `api healthcheck` (distroless has no curl).
- Runtime: read-only root filesystem, `tmpfs: /tmp`, `no-new-privileges`, non-root, 512 MB for the API, and `nofile: 65536` (Docker's default of 1024 stops the API near 1,000 sockets).
- Published to public GHCR as `ghcr.io/emiran0/idlecrafter-api`, tagged with the release, `sha-<12 hex>` and `latest`. Hosts never deploy `latest`; it is only what the weekly scan checks.

## 3. Compose layout (`deploy/`)

```
deploy/
├── compose.local.yml      # postgres only (used by root docker-compose.yml)
├── compose.vps.yml        # load-test stack for the VPS-sized Colima VM (§9)
├── compose.staging.yml    # api + postgres + Tailscale sidecar (HTTPS on the tailnet)
├── compose.prod.yml       # api + postgres; api joins the existing caddy_default network
├── deploy.sh              # forced command of the CI deploy key (§4)
├── env/                   # staging/prod .env examples (names and placeholders only)
├── postgres/              # postgresql.conf for prod (4 GB box) and staging
├── tailscale/serve.json   # sidecar: 443 → api:8080
├── caddy/idlecrafter.caddy   # site block for the existing Caddyfile (D54)
├── backup/                # backup, prune and restore-drill scripts, systemd units, RESTORE_LOG.md
├── vps/                   # Dozzle agent and the health push to Uptime Kuma
├── home/compose.yml       # home Docker LXC, next to staging: restic REST server + Dozzle UI
└── README.md              # the runbook (§10)
```
On each host the stack lives in `/opt/idlecrafter` (`compose.yml`, `.env` with mode 600, `deploy.sh`).

### Prod on the VPS
- `api` and `postgres` sit on an internal network. `api` also joins the existing Caddy's `caddy_default` network as `idlecrafter-api`. **No ports are published.** Caddy proxies everything, WebSockets included (`caddy/idlecrafter.caddy`); the API serves the icons itself (`SERVE_ASSETS=true`, immutable cache headers).
- `TRUSTED_PROXIES` is the `caddy_default` subnet.
- Postgres is tuned for the shared 4 GB box in `postgres/postgresql.conf`; the API pool uses 20 of its 50 connections.
- Docker rotates logs on every service (5 × 20 MB).

### Staging on Proxmox
- Same image, own database, `MAILER=log`. A Tailscale sidecar (`tag:staging`) gives the stack its tailnet name and HTTPS certificate and proxies to the API. Nothing is published on the LXC. The stack network has a fixed subnet, so `TRUSTED_PROXIES` can name the sidecar.
- A phone on the tailnet uses the `IdleCrafter (Staging)` scheme.

## 4. CI/CD (GitHub Actions)

| Workflow | Trigger | Steps |
|---|---|---|
| `backend-ci` | PR + main | fmt, clippy, nextest (with a Postgres service), sqlx offline check, `content check`, openapi diff, `domain` line coverage ≥ 90 % (cargo-llvm-cov), cargo-deny, cargo-audit |
| `content-ci` | PR touching `content/`, the content or domain crate | `content check`, `content simulate` on the base and head commits with the before/after diff in the job summary (no write permission) |
| `ios-ci` | PR touching `ios/` or `openapi/` | build only (D55): newest Xcode on `macos-latest`, `xcodebuild build` of the `IdleCrafter (Local)` scheme on an available iPhone simulator, then `ios/scripts/sync-strings.py --check`. The client is generated from the spec during the build. DerivedData is cached per Xcode version and package versions, so warm runs only rebuild what changed. Tests run locally (`ios/scripts/test.sh`), not in CI |
| `security` | PR + weekly | gitleaks, Trivy image scan |
| `release` | tag `v*` | build the image (linux/amd64), **Trivy image scan** (HIGH/CRITICAL fail the release), then push to GHCR; deploy staging, smoke `/readyz`; prod waits for **manual approval** (GitHub environment `production`), then deploys the same way |

How a deploy reaches a host (D52): the job joins the tailnet as an ephemeral `tag:ci` node, authenticated with GitHub's OIDC token, and SSHes as `deploy` with a per-host key that can only run `deploy.sh` (`deploy <tag>`, `rollback`, `status`). The script pulls, recreates the stack (migrations run at API startup), waits until it is healthy, and otherwise brings the previous tag back and fails the job. That rollback works because the API tolerates newer migrations, as long as they stay backward compatible for one release (BACKEND §5). Access rules: SECURITY §4. Secrets and variables: runbook 7.3.

## 5. Backups and restore

- **Nightly** (03:30, on the VPS): `pg_dump` to a file, then restic to the REST server on the home Docker LXC over Tailscale. It is **append-only**, so the VPS can add snapshots but never delete them. Pruning runs weekly at home: 7 daily, 4 weekly, 6 monthly. The repository is encrypted; its password is also kept offline.
- **Monthly restore drill** into a scratch database on staging, recorded in `deploy/backup/RESTORE_LOG.md` (runbook §5). Restoring prod for real: runbook 8.3.
- The VPS provider's snapshots are an extra layer, not the backup. WAL archiving is worth adding once losing a day of progress would hurt real players.

## 6. Monitoring

- **Beszel**: CPU, memory and disk of both hosts; alert over 80 % disk.
- **Logs**: JSON to stdout, read in **Dozzle** on the Docker LXC, which also shows the VPS through an agent on its tailnet address.
- **Uptime Kuma**: not set up, so nothing alerts when prod is down (runbook §6).
- **Metrics**: none (D52). `METRICS_ADDR` is parsed, but nothing listens on it.

## 7. Domain (temporary, D54), email (Resend, D51) and Sign in with Apple (D59)

All three are configuration only; the steps are in the runbook.

1. **Domain** (runbook §3): `idlecrafter.rezflixtv.com` until the game has its own. A Cloudflare A record, **DNS only**: proxied, every player would share Cloudflare's IPs in the rate limits. Moving means DNS, the Caddy block, `PUBLIC_BASE_URL` on prod and `Prod.xcconfig`. Installed apps keep calling the old address, so keep it running until nobody uses those builds.
2. **Email**: Resend over SMTP. Open and click tracking stay **off**, the API key has "sending access" only, and the domain needs SPF, DKIM and DMARC records. The VPS blocks outgoing 25, 465 and 587, so prod uses port 2465. Limits of the free tier: 3,000 mails a month, 100 a day. Check with `admin-cli mail test <address>`; failures are logged as `sending code failed` with the relay's status code, never the address. To try it locally, run a mail catcher (e.g. Mailpit) with `SMTP_HOST=localhost` and `SMTP_TLS=none`.
3. **Sign in with Apple** (runbook §4): four `APPLE_*` values per host, all or none. The API needs outgoing 443 to `appleid.apple.com`. The mail sender must be registered with Apple, or mails to players who hide their address are dropped.

## 8. Operator CLI (`admin-cli`)

On a host: `docker compose exec api /app/admin-cli <command>`. Locally: `cargo run -p admin-cli -- <command>`. There is no HTTP surface: shell access plus the database credentials are the trust boundary (D46).

Every write needs `--reason` and an operator (`--operator`, else `$ADMIN_OPERATOR`, else `$USER`, which the container doesn't have). It writes an `audit_log` row `admin.<action>` and is a **dry run** (executed, then rolled back, so refusals show) unless `--yes`. `<user>` is a username or a user id.

| Command | Does |
|---|---|
| `user show <user>` | id, created, verified, gold/energy as saved, live sessions, active sanctions |
| `sessions revoke <user>` | revoke every session; open sockets close at their next heartbeat (≤ `WS_PING_SECS`) |
| `sanction add <user> ban\|mute\|market-freeze [--for 7d \| --until <RFC 3339>]` | permanent unless timed; a ban also revokes every session (D47) |
| `sanction lift <user> <kind>`, `sanction list <user>` | lift the active ones (kept, marked lifted) / full history |
| `reports list [--status open\|closed] [--limit N] [--after <report id>]`, `reports show <id>` | the chat report queue with the reported message |
| `reports close <message id> --resolution dismissed\|message-deleted\|sanctioned` | closes every report on the message; `message-deleted` blanks it and removes it from open chats |
| `grant <user> [--gold N] [--item key=qty]… [--instance key:tier:level]…` | adds, through the gameplay pipeline (the player's devices get the events) |
| `revoke <user> …` (same flags) | removes; refused if the player can't cover it (idle instances only) |
| `trade show <id>`, `trade reverse <id>` | undoes a market trade both ways; refused on any shortfall (D47) |
| `mail test <address>` | sends through the configured mailer (`MAILER=log` logs without the address) |

## 9. Load testing

On a Mac, with Colima (D48). The VM is sized like the VPS so API and Postgres compete for the same 2 vCPU / 4 GB:

```bash
colima start -p vps --cpu 2 --memory 4 --disk 40      # switches the docker context; `docker context use colima` to switch back
docker --context colima-vps build -f backend/Dockerfile -t idlecrafter-api:local .
docker --context colima-vps compose -f deploy/compose.vps.yml up -d
export DATABASE_URL=postgres://idlecrafter:load-test-only@127.0.0.1:55432/idlecrafter
cargo run --release -p api-load -- seed-dataset --players 10000
cargo run --release -p api-load -- run --url http://127.0.0.1:18080 --users 500 --rps 200 --seconds 60
ulimit -n 8192 && cargo run --release -p ws-load -- --clients 1000 --seconds 60 --url ws://127.0.0.1:18080
docker --context colima-vps stats --no-stream                # memory and CPU while it runs
cargo run --release -p api-load -- cleanup
docker --context colima-vps compose -f deploy/compose.vps.yml down -v && colima stop -p vps
```
Dev and staging only: both tools write straight to the database. Their users carry a placeholder password hash, so cleanup never touches a real account. Results go in BACKEND §9.

## 10. Runbook

`deploy/README.md`: releasing, domain, Sign in with Apple, restore drill, what lives where on each host, everyday commands, pausing a stack, troubleshooting, and where to find the first-time setup.
