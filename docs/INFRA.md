# Infrastructure and Deployment

## 1. Environments

| Env | Where | URL | Mail |
|---|---|---|---|
| Local | Your Mac: `docker compose` (Postgres) + `cargo run -p api` | `http://localhost:8080` | `log` |
| Staging | Home Proxmox → Docker LXC (Portainer shows the stack as external) | `https://idlecrafter-staging.<tailnet>.ts.net` (Tailscale sidecar, tailnet only) | `log` |
| Prod | netcup VPS `rezflix-relay` (2 vCPU, 4 GB RAM, 100 GB SSD, x86_64) behind the existing Caddy container | `https://idlecrafter.rezflixtv.com` (temporary, D54) | `smtp` (Resend, D51) |

Prod is public at `idlecrafter.rezflixtv.com` (D54), a subdomain of the owner's existing domain until the game has its own. First-time setup: §10.

## 2. Containers

- `backend/Dockerfile` (in since Phase 11, D48; build from the repo root: `docker build -f backend/Dockerfile .`): multi-stage, on Debian 13 (D53). A `rust:<version>-slim-trixie` builder with cargo-chef for cached dependency layers builds a release binary, which goes into `gcr.io/distroless/cc-debian13:nonroot`. Builder and runtime move between Debian releases together, so the binary always matches the runtime's glibc. Content and icons are copied to `/app/content`. The healthcheck is the binary's own `api healthcheck` subcommand (distroless has no curl). The image also carries `/app/admin-cli` (§8).
- Runtime flags: `read_only: true`, `tmpfs: /tmp`, `security_opt: no-new-privileges`, `user: nonroot`, `mem_limit` (API 512 MB), `ulimits: nofile: 65536` (Docker's default 1024 runs out near 1k sockets and the API stops accepting; found by the Phase 11 load test).
- Images are published to GHCR as `ghcr.io/emiran0/idlecrafter-api` (public; linux/amd64), tagged with the release tag, `sha-<12 hex>` and `latest` (the weekly scan's target; hosts never deploy `latest`). Hosts pull without credentials (D52).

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
└── README.md              # first-time setup (§10)
```
On each host the stack lives in `/opt/idlecrafter` (`compose.yml`, `.env` with mode 600, `deploy.sh`).

### Prod on the VPS
- `api` and `postgres` sit on an internal network. `api` also joins the existing Caddy container's network `caddy_default` under the alias `idlecrafter-api` (so another stack's `api` can't collide). **No ports are published.**
- The API serves the icons itself (`SERVE_ASSETS=true`, immutable cache headers; D52); Caddy proxies everything:
  ```
  idlecrafter.rezflixtv.com {
      encode zstd gzip
      header Strict-Transport-Security "max-age=31536000; includeSubDomains"
      reverse_proxy idlecrafter-api:8080
      tls {
          dns cloudflare {env.CLOUDFLARE_API_TOKEN}
          resolvers 1.1.1.1
      }
  }
  ```
  WebSocket upgrades pass through `reverse_proxy` automatically.
- `TRUSTED_PROXIES` is set to the `caddy_default` subnet.
- Postgres tuning for 4 GB (shared with Caddy and other containers), in `postgres/postgresql.conf`: `shared_buffers=768MB`, `effective_cache_size=2GB`, `work_mem=8MB`, `maintenance_work_mem=128MB`, `max_connections=50`. The API pool uses 20 connections.
- Docker log rotation (`json-file`, 5 × 20 MB) on every service.

### Staging on Proxmox
- Same images, own database, `MAILER=log`. A Tailscale sidecar container (userspace networking, tagged `tag:staging`) gives the stack its own tailnet name `idlecrafter-staging` and a valid HTTPS certificate, and proxies to the API (`tailscale/serve.json`). Nothing is published on the LXC. The stack network has a fixed subnet so `TRUSTED_PROXIES` names the sidecar.
- Your iPhone on the tailnet uses the Staging build config (`API_BASE_URL` in `Overrides.xcconfig`).

## 4. CI/CD (GitHub Actions)

| Workflow | Trigger | Steps |
|---|---|---|
| `backend-ci` | PR + main | fmt, clippy, nextest (with a Postgres service), sqlx offline check, `content check`, openapi diff, `domain` line coverage ≥ 90 % (cargo-llvm-cov), cargo-deny, cargo-audit |
| `content-ci` | PR touching `content/`, the content or domain crate | `content check`, `content simulate` on the base and head commits with the before/after diff in the job summary (no write permission) |
| `ios-ci` | PR touching `ios/` or `openapi/` | build only (D55): newest Xcode on `macos-latest`, `xcodebuild build` of the `IdleCrafter (Local)` scheme on an available iPhone simulator, then `ios/scripts/sync-strings.py --check`. The client is generated from the spec during the build. DerivedData is cached per Xcode version and package versions, so warm runs only rebuild what changed. Tests run locally (`ios/scripts/test.sh`), not in CI |
| `security` | PR + weekly | gitleaks, Trivy image scan |
| `release` | tag `v*` | build the image (linux/amd64), **Trivy image scan** (HIGH/CRITICAL fail the release), then push to GHCR; deploy staging, smoke `/readyz`; prod waits for **manual approval** (GitHub environment `production`), then deploys the same way |

How a deploy reaches a host (D52): the job joins the tailnet as an **ephemeral** node tagged `tag:ci`, authenticated with GitHub's OIDC token (Tailscale workload identity: no Tailscale secret is stored). The tailnet policy lets `tag:ci` reach **only TCP 22** on the two deploy hosts' Tailscale IPs and TCP 443 on the staging sidecar (for the smoke test) (the VPS and the Docker LXC stay untagged, owner devices). The job SSHes as `deploy` with a per-host key whose `authorized_keys` entry forces `deploy.sh`, which accepts only `deploy <tag>`, `rollback` and `status`. `deploy.sh` pulls, recreates the stack (migrations run at API startup), waits for the container to be healthy, runs `api healthcheck` inside it, and on any failure brings the previous tag back and fails the job. It logs to `deploy.log` on the host. Because the API tolerates migrations newer than itself, that rollback still starts after a migrating release, as long as migrations stay backward compatible for one release (BACKEND §5).

GitHub environments (`staging`, `production`: tag rule `v*`, required reviewer on production) hold the deploy key (secret) and the host name, `known_hosts` and staging URL (variables); the Tailscale OIDC client id and audience are repository variables (not secrets). Nothing is in the repo. The weekly `security` run also rescans the published `latest` image.

## 5. Backups and restore

- **Nightly** (03:30, systemd timer on the VPS): `pg_dump -Fc` to a temp file, then into restic on the **REST server** on the home Docker LXC (next to staging) over Tailscale. The REST server runs **append-only** with private repos, so the VPS can add snapshots but never delete them; retention (7 daily, 4 weekly, 6 monthly) and pruning run weekly on the home server (`backup/prune.sh`). The repository is encrypted (`RESTIC_PASSWORD`, also kept offline). A successful run pings an Uptime Kuma push monitor.
- **Optional later**: WAL archiving (e.g. pgBackRest) for point-in-time recovery once there are real players.
- **Monthly restore drill** (`backup/restore-drill.sh` on the staging host): restores the latest snapshot into a scratch database `restore_drill` on staging Postgres, checks every migration applied and the core tables readable, compares the migration version with staging, drops it, and prints a line for `deploy/backup/RESTORE_LOG.md`. Staging's own data is never replaced.
- The VPS provider's snapshots are an extra layer, not the main backup.

## 6. Monitoring

- **Uptime Kuma** (Raspberry Pi; optional, set up later): staging `/readyz` over the tailnet; prod through a **push monitor** fed every minute by `vps/health-push.sh` (runs `api healthcheck` in the container), and/or an HTTP monitor on `https://idlecrafter.rezflixtv.com/healthz`; the nightly backup's push monitor. Alerts go to Kuma's notification channel.
- **Beszel** (existing): CPU, memory and disk of both hosts; alert on disk over 80 %.
- **Logs**: JSON to stdout, rotated by Docker, read in **Dozzle** on the home Docker LXC, which also shows the VPS through a Dozzle agent bound to the VPS's tailnet address (Docker socket read-only).
- **Metrics**: deferred (D52). There is no Prometheus; `METRICS_ADDR` is parsed but nothing listens on it yet. Add a `/metrics` endpoint and a scraper when there is a need for request-level dashboards.

## 7. Domain (temporary, D54), email (Resend, D51) and Sign in with Apple (D59)

Built so that connecting them is configuration only:
1. **Domain**: `idlecrafter.rezflixtv.com` until the game has its own (D54). Cloudflare A record to the VPS, **DNS only** (proxied, the API would see Cloudflare's IPs and the per-IP limits would lump players together); the Caddy block (`caddy/idlecrafter.caddy`) gets its certificate by Cloudflare DNS-01 like the owner's other sites; prod `.env` `PUBLIC_BASE_URL` (`ASSET_BASE_URL` follows it); `Prod.xcconfig`. Moving to another domain repeats these four steps (runbook 6.6).
2. **Email** (Resend over SMTP, D51):
   - In Resend: the sending domain is verified (SPF and DKIM records come from Resend's dashboard); turn **off** open and click tracking for it; create an API key with "sending access" only.
   - DNS: add a DMARC record if the domain has none, e.g. TXT `_dmarc.<domain>` = `v=DMARC1; p=none;` (tighten to `quarantine` once reports look clean).
   - Env (secrets file on the host, never committed):
     ```
     MAILER=smtp
     SMTP_HOST=smtp.resend.com
     SMTP_PORT=2465           # implicit TLS; the prod VPS blocks 25/465/587 (2587 = STARTTLS also works)
     SMTP_USER=resend
     SMTP_PASSWORD=re_...     # the API key
     MAIL_FROM="IdleCrafter <noreply@rezflixtv.com>"
     ```
   - Check: `admin-cli --operator <you> --reason "mail check" mail test <address>` waits for the relay and prints its status code on failure. Code mails are sent in the background; failures are logged as `sending code failed` with the user id and the relay's status code (never the address).
   - Free tier limits (3,000 a month, 100 a day): watch the Resend dashboard; moving to another provider is a change of the `SMTP_*` values only.
   - Local check without sending real mail: run a mail catcher (e.g. Mailpit) on localhost and set `SMTP_HOST=localhost`, its port, and `SMTP_TLS=none`.
3. **Sign in with Apple** (D59): `APPLE_CLIENT_ID` (the app's bundle id), `APPLE_TEAM_ID`, `APPLE_KEY_ID` and `APPLE_PRIVATE_KEY` (the `.p8` text) in each host's `.env`; all four or none. Portal steps: runbook 6.7. The API calls `https://appleid.apple.com` (public keys about once a day, two calls when a connected account is deleted), so outgoing 443 must be open. The mail sender must be registered with Apple, or mails to players who hide their address are dropped.

## 8. Operator CLI (`admin-cli`)

Run on the host, inside the API container, with the API's environment (D46): `docker compose exec api /app/admin-cli <command>`. The container has no `$USER`, so writes and `mail test` need `--operator <you>` (or `-e ADMIN_OPERATOR=<you>` on `exec`) as well as `--reason`. Locally: `cargo run -p admin-cli -- <command>` (debug builds read `.env`). `admin-cli help` lists everything. Shell access plus the database credentials are the trust boundary: there is no HTTP surface.

- Every write needs `--reason`, writes an `audit_log` row `admin.<action>` (operator, reason, details; request id `admin-<uuid>`) and is a **dry run** (executed, then rolled back, so refusals show) unless `--yes`. The operator name is `--operator`, else `$ADMIN_OPERATOR`, else `$USER`.
- `<user>` is a username or a user id.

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

## 10. First-time setup

`deploy/README.md` is the runbook: Tailscale (the Docker LXC joins the tailnet, tags `ci`/`staging`, the grants and policy tests, OIDC trust credential, the sidecar key), GitHub (deploy keys, `known_hosts`, repository variables, the two environments), the `deploy` user and forced-command key on each host, backups (REST server on the Docker LXC, nightly timer on the VPS, weekly prune, monthly drill), Dozzle, optional Uptime Kuma, and the first release. Its §7 lists every file, env variable, secret and port on each host and outside, everyday commands, and how to pause and resume a stack (7.8); §8 is troubleshooting (release workflow, sidecar, backups, hosts, database, password rotation).
