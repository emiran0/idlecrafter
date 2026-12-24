# Deploy runbook

Running, changing and repairing the servers (INFRA, D52). Every `v*` tag deploys staging by itself, and prod
after you approve it in GitHub.

```
deploy/
├── compose.prod.yml        → VPS:          /opt/idlecrafter/compose.yml
├── compose.staging.yml     → Docker LXC:   /opt/idlecrafter/compose.yml
├── deploy.sh               → both hosts:   /opt/idlecrafter/deploy.sh   (the CI key's forced command)
├── env/*.env.example       → both hosts:   /opt/idlecrafter/.env        (mode 600)
├── postgres/               → both hosts:   /opt/idlecrafter/postgres/postgresql.conf (staging: the .staging file)
├── tailscale/serve.json    → Docker LXC:   /opt/idlecrafter/tailscale/serve.json
├── caddy/idlecrafter.caddy → VPS Caddy: the site block in its Caddyfile (§3, D54)
├── backup/                 → VPS: backup.sh + systemd/; Docker LXC: restore-drill.sh, prune.sh
├── vps/                    → VPS:          /opt/idlecrafter/ops/ (Dozzle agent, optional health push)
└── home/compose.yml        → Docker LXC:   /opt/idlecrafter-ops/compose.yml (restic REST server + Dozzle UI)
```

## 1. Rebuilding a host

The first-time setup (Tailscale, GitHub environments, the `deploy` user, backups, Dozzle) is done and no longer
kept here. If you ever need it again, its last version is:
```bash
git show 8b1c408:deploy/README.md
```
"Setup 2.2" below means section 2.2 of that version. With §7 and your password manager it is all a rebuild needs.

## 2. Releasing

On your **Mac**, on an up-to-date `main`:
```bash
git tag -a v0.15.0 -m "v0.15.0: <what changed>"
git push origin v0.15.0
```
Tags must look like `vMAJOR.MINOR.PATCH`. GitHub → **Actions** → **release** then runs three jobs: build, scan and
publish; deploy staging; deploy prod. Try staging first (the **IdleCrafter (Staging)** scheme with Tailscale on;
email codes are in the API log in Dozzle), then **Review deployments** → **production** → **Approve and deploy**.

`deploy.sh` rolls back by itself when a new version doesn't become healthy. If one misbehaves later, on the host:
```bash
sudo -u deploy /opt/idlecrafter/deploy.sh rollback
```
That only works while every migration stays backward compatible for one release (BACKEND §5).

A release changes **only the image**. Copy changed compose files, `deploy.sh` and configs to the hosts yourself (7.7).

## 3. Public domain (D54)

Prod is served at `https://idlecrafter.rezflixtv.com` until the game has its own domain. To set it up again
(or move to another name, with the same steps):
1. **Cloudflare** → `rezflixtv.com` → **DNS** → **Add record**: type **A**, name `idlecrafter`, the VPS's public
   IPv4 (`curl -4 -s ifconfig.me` on the VPS), proxy status **DNS only** (grey cloud). Proxied, the API would see
   Cloudflare's addresses instead of players' and the per-IP limits would lump everyone together.
2. **Caddy** (VPS): paste `deploy/caddy/idlecrafter.caddy`'s block at the end of `~/caddy/Caddyfile`. Edit with
   `nano` (it writes in place): the file is bind-mounted alone, and an editor that replaces the file leaves the
   container on the old one. Then:
   ```bash
   docker exec caddy grep -c idlecrafter /etc/caddy/Caddyfile      # not 0
   docker exec caddy caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
   docker exec caddy caddy reload --config /etc/caddy/Caddyfile --adapter caddyfile
   ```
3. **Prod `.env`**: `PUBLIC_BASE_URL=https://idlecrafter.rezflixtv.com`, then
   `cd /opt/idlecrafter && sudo -u deploy docker compose up -d`.
4. **Check** (from anywhere): `curl https://idlecrafter.rezflixtv.com/readyz` prints `ready`, and
   `curl -sI https://idlecrafter.rezflixtv.com/healthz` shows `strict-transport-security` and `via: 1.1 Caddy`.
5. **App**: `ios/Config/Prod.xcconfig` has the same URL; the **IdleCrafter (Prod)** scheme builds against it.
   Prod and Staging share a bundle id, so delete the app from the phone when switching between them.

## 4. Sign in with Apple (D59)

Without these values the app's button answers "isn't available right now"; everything else works.
At [developer.apple.com/account](https://developer.apple.com/account) → **Certificates, Identifiers & Profiles**:
1. **Identifiers** → your App ID (the bundle id: `IC_BUNDLE_ID_PREFIX` from `ios/Config/Overrides.xcconfig` + `.app`).
   Tick **Sign in with Apple** (as a primary App ID) and save. If the App ID isn't there, run the app once from
   Xcode on your iPhone with your paid team selected through `DEVELOPMENT_TEAM`; Xcode creates it.
2. **Keys** → **+** → name it, tick **Sign in with Apple** → **Configure** → choose that App ID → **Register** →
   **Download**. The `.p8` file can be downloaded **once**: keep it in your password manager. Note the **Key ID**.
3. Your **Team ID** is under **Membership details**.
4. **Update the compose file on both hosts first**: releases never copy it, and the old one doesn't pass the
   `APPLE_` values to the server. On your Mac, from the repository folder on an up-to-date `main`:
   ```bash
   scp deploy/compose.staging.yml you@docker-lxc:/tmp/
   scp deploy/compose.prod.yml you@rezflix-relay:/tmp/
   ```
   On the Docker LXC, then on the VPS (with `compose.prod.yml`):
   ```bash
   sudo install -o deploy -g deploy -m 640 /tmp/compose.staging.yml /opt/idlecrafter/compose.yml
   ```
5. Put the four values in `/opt/idlecrafter/.env` on each host (`sudo -u deploy nano /opt/idlecrafter/.env`):
   ```
   APPLE_CLIENT_ID=<bundle id>
   APPLE_TEAM_ID=<team id>
   APPLE_KEY_ID=<key id>
   APPLE_PRIVATE_KEY=<the key on one line>
   ```
   This prints the key on one line (on your Mac): `grep -v -- ----- AuthKey_*.p8 | tr -d '\n'`.
   Then `cd /opt/idlecrafter && sudo -u deploy docker compose up -d`. A wrong key stops the server at start
   with `config: APPLE_PRIVATE_KEY`, so check `docker compose logs api`.
6. **Services** → **Sign in with Apple for Email Communication** → **Configure**: add the domain `rezflixtv.com` and the
   sender `noreply@rezflixtv.com`. Without it, code mails to players who hide their email never arrive.
7. **Check** on your iPhone: sign in with Apple, pick a name, log out, sign in again. Then delete that account in
   Profile; IdleCrafter should be gone from Settings → your name → Sign in with Apple.

## 5. Monthly restore drill

Loads the newest prod snapshot into a throwaway database in staging's Postgres, checks it and deletes it.
Staging's own data is never touched. On the **Docker LXC**, with staging running:
```bash
sudo -u deploy /opt/idlecrafter/backup/restore-drill.sh
```
A good run ends with `restore drill: OK` and a table row; `OK (staging is at migration …)` is fine too. Paste the
row at the end of `deploy/backup/RESTORE_LOG.md` and commit it.

## 6. Uptime Kuma (optional, on the Pi)

Not set up yet. In Kuma (**Add New Monitor**):

1. **Staging**: Monitor Type **HTTP(s)**, Friendly Name `idlecrafter staging`,
   URL `https://idlecrafter-staging.<tailnet>.ts.net/readyz`, Heartbeat Interval `60` → **Save**.
2. **Prod health**: Monitor Type **Push**, Friendly Name `idlecrafter prod`, Heartbeat Interval `120` → **Save**.
   Copy the **Push URL** it shows, but replace the host part with the Pi's tailnet name (e.g.
   `http://raspberrypi:3001/api/push/AbC123`) and drop everything from `?` on. On your **Mac**:
   ```bash
   scp deploy/vps/health-push.sh deploy/vps/idlecrafter-health.service deploy/vps/idlecrafter-health.timer you@rezflix-relay:/tmp/
   ```
   On the **VPS**:
   ```bash
   sudo install -o deploy -g deploy -m 750 /tmp/health-push.sh /opt/idlecrafter/ops/health-push.sh
   echo 'KUMA_HEALTH_PUSH_URL=http://raspberrypi:3001/api/push/AbC123' | sudo tee /opt/idlecrafter/ops/health-push.env
   sudo install -m 644 /tmp/idlecrafter-health.service /tmp/idlecrafter-health.timer /etc/systemd/system/
   rm /tmp/health-push.sh /tmp/idlecrafter-health.*
   sudo systemctl daemon-reload && sudo systemctl enable --now idlecrafter-health.timer
   ```
   The monitor turns green within two minutes.
3. **Backups**: Monitor Type **Push**, Friendly Name `idlecrafter backup`, Heartbeat Interval `90000`
   (25 hours) → **Save**, and on the **VPS**:
   ```bash
   echo 'KUMA_BACKUP_PUSH_URL=http://raspberrypi:3001/api/push/XyZ789' | sudo -u deploy tee /opt/idlecrafter/backup/backup.env
   ```
4. In each monitor, under **Notifications**, tick your notification channel.

## 7. Reference: what lives where

Everything below exists only on the hosts or in the services named, never in this repository. If a host has to
be rebuilt, this section plus your password manager is what you need.

### 7.1 VPS `rezflix-relay` (prod)

| Path | Owner, mode | What |
|---|---|---|
| `/opt/idlecrafter/` | deploy, 755 | the stack folder (`sudo chmod 755` if it was made 750) |
| `/opt/idlecrafter/compose.yml` | deploy, 640 | copy of `deploy/compose.prod.yml` (project `idlecrafter-prod`) |
| `/opt/idlecrafter/.env` | deploy, **600** | prod settings and secrets (7.4) |
| `/opt/idlecrafter/deploy.sh` | deploy, 750 | copy of `deploy/deploy.sh`; the CI key's forced command |
| `/opt/idlecrafter/postgres/postgresql.conf` | deploy, **644** | copy of `deploy/postgres/postgresql.conf` (Postgres in the container must read it) |
| `/opt/idlecrafter/deploy.log` | deploy | every deploy, rollback and refusal, with timestamps |
| `/opt/idlecrafter/.previous-tag` | deploy | the release `rollback` returns to |
| `/opt/idlecrafter/backup/backup.sh` | deploy, 750 | nightly backup (copy of `deploy/backup/backup.sh`) |
| `/opt/idlecrafter/backup/restic.env` | deploy, **600** | backup server address and repository password (7.4) |
| `/opt/idlecrafter/backup/backup.env` | deploy | optional: `KUMA_BACKUP_PUSH_URL` |
| `/opt/idlecrafter/ops/compose.yml` | root, 644 | copy of `deploy/vps/compose.ops.yml` (project `idlecrafter-ops`) |
| `/opt/idlecrafter/ops/.env` | root | `TAILSCALE_IP=100.x.y.z` |
| `/opt/idlecrafter/ops/health-push.sh`, `health-push.env` | deploy / root | optional Uptime Kuma push (§6) |
| `/etc/systemd/system/idlecrafter-backup.{service,timer}` | root, 644 | nightly backup at 03:30 |
| `/etc/systemd/system/idlecrafter-health.{service,timer}` | root, 644 | optional, every minute |
| `/home/deploy/.ssh/authorized_keys` | deploy, 600 | one line: forced command + `ci-prod.pub` |

Docker on the VPS: containers `idlecrafter-prod-api-1`, `idlecrafter-prod-postgres-1`; volume
`idlecrafter-prod_pgdata` (**the prod database**); networks `idlecrafter-prod_internal` and your
`caddy_default` (alias `idlecrafter-api`); `idlecrafter-ops-dozzle-agent-1` on `<tailscale ip>:7007`; volume
`idlecrafter-restic-cache` (restic's cache, safe to delete).

### 7.2 Docker LXC `docker-lxc` (staging, backups, logs)

| Path | Owner, mode | What |
|---|---|---|
| `/etc/pve/lxc/<id>.conf` (on the **Proxmox host**) | root | the two `lxc.` TUN lines from setup 1.1 |
| `/opt/idlecrafter/` | deploy, 755 | the stack folder |
| `/opt/idlecrafter/compose.yml` | deploy, 640 | copy of `deploy/compose.staging.yml` (project `idlecrafter-staging`) |
| `/opt/idlecrafter/.env` | deploy, **600** | staging settings and secrets (7.4) |
| `/opt/idlecrafter/deploy.sh`, `deploy.log`, `.previous-tag` | deploy | as on the VPS |
| `/opt/idlecrafter/postgres/postgresql.conf` | deploy, **644** | copy of `deploy/postgres/postgresql.staging.conf` (Postgres must read it) |
| `/opt/idlecrafter/tailscale/serve.json` | deploy, 640 | copy of `deploy/tailscale/serve.json` |
| `/opt/idlecrafter/backup/restore-drill.sh` | deploy, 750 | monthly drill |
| `/opt/idlecrafter/backup/restic.env` | deploy, **600** | same content as the VPS's |
| `/opt/idlecrafter/backup/RESTORE_LOG.md` | deploy | drill results (copy rows into the repo) |
| `/opt/idlecrafter-ops/compose.yml` | root | copy of `deploy/home/compose.yml` (project `idlecrafter-home`) |
| `/opt/idlecrafter-ops/.env` | root | `RESTIC_DATA_DIR`, `VPS_AGENT`, `REST_PORT` (yours: `8001`) |
| `/opt/idlecrafter-ops/dozzle/users.yml` | root | Dozzle login (setup 5.1) |
| `/opt/idlecrafter-ops/prune.sh` | root, 750 | weekly retention |
| `/root/.idlecrafter-restic` | root, **600** | the restic repository password, for `prune.sh` |
| `/srv/restic/idlecrafter/` | root | **the backups** (encrypted restic repository) |
| root's crontab | root | Sundays 05:00 `prune.sh`, log in `/var/log/idlecrafter-prune.log` |
| `/home/deploy/.ssh/authorized_keys` | deploy, 600 | one line: forced command + `ci-staging.pub` |

Docker on the LXC: `idlecrafter-staging-{api,postgres,tailscale}-1`; volumes `idlecrafter-staging_pgdata` and
`idlecrafter-staging_tailscale-state` (the sidecar's tailnet identity; deleting it needs a new auth key);
network `idlecrafter-staging_stack` on `172.31.250.0/24` (api `.3`, sidecar `.2`); `idlecrafter-home-rest-server-1`
on `REST_PORT`, `idlecrafter-home-dozzle-1` on `8888`.

### 7.3 Outside the hosts

| Where | What |
|---|---|
| Tailscale → Access controls | tags `ci`, `staging`; grants (you → everything; `tag:ci` → both hosts' IPs `tcp:22`, `tag:staging` `tcp:443`); tests |
| Tailscale → Settings → Trust credentials | the OIDC credential for GitHub (immutable subject, setup 1.6, Auth Keys write, tag `ci`) |
| Tailscale → Machines | `rezflix-relay`, `docker-lxc` (key expiry off), `idlecrafter-staging` (`tag:staging`), short-lived CI nodes |
| GitHub → Settings → Secrets and variables | repository variables `TS_OIDC_CLIENT_ID`, `TS_OIDC_AUDIENCE` |
| GitHub → Settings → Environments | `staging`, `production` (required reviewer, tag rule `v*`) with `DEPLOY_HOST`, `DEPLOY_KNOWN_HOSTS`, `DEPLOY_SSH_KEY`, `STAGING_URL` |
| GitHub → Packages | `ghcr.io/emiran0/idlecrafter-api` (public), tags `vX.Y.Z`, `sha-…`, `latest` |
| Resend | domain `rezflixtv.com`; the prod API key (sending access) |

### 7.4 The env files, variable by variable

**Prod `/opt/idlecrafter/.env`** (template `deploy/env/prod.env.example`):

| Variable | Value | Notes |
|---|---|---|
| `IMAGE_TAG` | e.g. `v0.12.0` | changed only by `deploy.sh` |
| `POSTGRES_PASSWORD` | `openssl rand -hex 32` | only applied when the database is **first created**; see 8.6 to change it later |
| `IP_HASH_SECRET` | `openssl rand -hex 32` | keys the hashed client IPs; changing it just makes old hashes unmatchable |
| `PUBLIC_BASE_URL` | `https://idlecrafter.rezflixtv.com` | temporary domain (D54); icon URLs follow it |
| `TRUSTED_PROXIES` | `caddy_default` subnet | `docker network inspect caddy_default -f '{{range .IPAM.Config}}{{.Subnet}}{{end}}'` |
| `SMTP_HOST`, `SMTP_PORT`, `SMTP_TLS`, `SMTP_USER` | `smtp.resend.com`, `2465`, empty, `resend` | the VPS blocks 25/465/587 (setup 3.5); `relay timed out` = blocked port |
| `SMTP_PASSWORD` | the prod Resend API key | |
| `MAIL_FROM` | `"IdleCrafter <noreply@rezflixtv.com>"` | keep the quotes |
| `APPLE_CLIENT_ID`, `APPLE_TEAM_ID`, `APPLE_KEY_ID`, `APPLE_PRIVATE_KEY` | from Apple (§4) | all four, or all empty |
| `RUST_LOG` | `info` | `debug` temporarily when investigating |

**Staging `/opt/idlecrafter/.env`** (template `deploy/env/staging.env.example`): `IMAGE_TAG`, `POSTGRES_PASSWORD`,
`IP_HASH_SECRET` (own values, never prod's), `PUBLIC_BASE_URL=https://idlecrafter-staging.<tailnet>.ts.net`,
`TS_AUTHKEY` (only read on the sidecar's first start), the four `APPLE_…` values (same as prod), `RUST_LOG`. Mail is always `log` on staging.

**`restic.env`** (VPS and LXC, template `deploy/backup/restic.env.example`):
`RESTIC_REPOSITORY=rest:http://idlecrafter:<REST password>@docker-lxc:<REST_PORT>/idlecrafter/` and
`RESTIC_PASSWORD=<repository password>`.

**`/opt/idlecrafter-ops/.env`** (LXC): `RESTIC_DATA_DIR=/srv/restic`, `VPS_AGENT=rezflix-relay:7007`, `REST_PORT=8001`.
**`/opt/idlecrafter/ops/.env`** (VPS): `TAILSCALE_IP=<the VPS's 100.x address>`.

To change a setting (except `IMAGE_TAG`): edit the file with `sudo -u deploy nano …`, then apply it with
```bash
cd /opt/idlecrafter && sudo -u deploy docker compose up -d     # recreates only what changed
```

### 7.5 Secrets to keep in your password manager

| Secret | Used in | If lost |
|---|---|---|
| **restic repository password** | both `restic.env`, `/root/.idlecrafter-restic` | **backups can never be read**: keep it safe |
| REST server password (user `idlecrafter`) | both `restic.env` | reset: `docker compose exec rest-server create_user idlecrafter` on the LXC |
| prod `POSTGRES_PASSWORD`, `IP_HASH_SECRET` | prod `.env` | the `.env` on the VPS is the source; rotate per 8.6 |
| staging `POSTGRES_PASSWORD`, `IP_HASH_SECRET` | staging `.env` | same |
| prod Resend API key | prod `.env` | create a new one in Resend, update `.env`, `up -d` |
| Sign in with Apple key (`.p8`) | both `.env` | Apple lets you download it once: revoke it, make a new one (§4), update `.env`, `up -d` |
| `ci-staging`, `ci-prod` private keys | GitHub environment secrets | make a new pair (setup 2.1), replace secret and `authorized_keys` |
| Dozzle password | `dozzle/users.yml` | regenerate (setup 5.1) |
| Tailscale sidecar auth key | staging `.env` | one-time; make a new one only when re-creating the sidecar |

### 7.6 Ports

| Host | Port | Service | Reachable from |
|---|---|---|---|
| VPS | 22 | SSH | you, `tag:ci` (tailnet) |
| VPS | 7007 (tailnet IP only) | Dozzle agent | your devices (tailnet) |
| VPS | none | API, Postgres | only Docker networks; the public route is Caddy's 443 (§3) |
| LXC | 22 | SSH | you, `tag:ci` |
| LXC | `REST_PORT` (8001) | restic REST server | LAN and your tailnet devices (password protected) |
| LXC | 8888 | Dozzle UI | LAN and your tailnet devices (login) |
| `idlecrafter-staging` | 443 | staging API (HTTPS) | your devices, `tag:ci` |

### 7.7 Everyday commands

```bash
# What runs, which release, healthy?
sudo -u deploy /opt/idlecrafter/deploy.sh status
# API logs (or use Dozzle)
cd /opt/idlecrafter && sudo docker compose logs --tail 100 -f api
# Deploy history
sudo tail -n 30 /opt/idlecrafter/deploy.log
# Back to the previous release
sudo -u deploy /opt/idlecrafter/deploy.sh rollback
# Operator CLI (INFRA §8), e.g. on prod. Reads need nothing more; writes and `mail test` need --operator
# and --reason (the container has no $USER), and writes are dry runs unless --yes:
cd /opt/idlecrafter && sudo docker compose exec api /app/admin-cli user show <username>
cd /opt/idlecrafter && sudo docker compose exec api /app/admin-cli --operator <you> --reason "mail check" mail test <address>
# psql into the database
cd /opt/idlecrafter && sudo docker compose exec postgres psql -U idlecrafter -d idlecrafter
# Backups: list snapshots (VPS)
sudo -u deploy docker run --rm --network host --env-file /opt/idlecrafter/backup/restic.env restic/restic:0.20.0 snapshots
# Timers
systemctl list-timers 'idlecrafter-*'
```

**Updating a file from the repo on a host** (e.g. a new `deploy.sh` or compose file): `scp` it to `/tmp` from the
Mac and `install` it over the old one with the same owner and mode as in 7.1/7.2. Compose changes
take effect with `sudo -u deploy docker compose up -d` in `/opt/idlecrafter`. The release workflow never copies
these files: only the image changes on a deploy.

### 7.8 Pausing and resuming a stack

Use `docker compose stop` in the stack folder: it stops the containers and keeps everything (containers,
network, data volumes); `docker compose start` brings exactly that back. With `restart: unless-stopped`, a
stopped stack **stays stopped across reboots** until you start it. Never use `down -v` for a pause: it deletes
the database volume (plain `down` keeps volumes but removes the containers; `stop` is simpler).

**Prod (VPS).** Stop the backup timer too, or the 03:30 backup fails with `service "postgres" is not running`:
```bash
# pause
sudo systemctl stop idlecrafter-backup.timer && cd /opt/idlecrafter && sudo docker compose stop
# resume
cd /opt/idlecrafter && sudo docker compose start && sudo systemctl start idlecrafter-backup.timer
# check
sudo -u deploy /opt/idlecrafter/deploy.sh status
```
`systemctl stop` pauses the timer until the next reboot; to keep it off across reboots use
`sudo systemctl disable --now idlecrafter-backup.timer` and later `sudo systemctl enable --now idlecrafter-backup.timer`.
With the optional health push (§6), stop and start `idlecrafter-health.timer` the same way, or Kuma reports prod
down. The Dozzle agent (`/opt/idlecrafter/ops`) can keep running.

**Staging (Docker LXC).**
```bash
# pause
cd /opt/idlecrafter && docker compose stop
# resume
cd /opt/idlecrafter && docker compose start
```
While stopped, `idlecrafter-staging` is offline in Tailscale and the staging URL doesn't answer; on start the
sidecar reconnects with its saved identity (no new key). Leave the ops stack (`/opt/idlecrafter-ops`: backup
server, Dozzle) running: the VPS's nightly backups need the backup server even while staging is paused.

**While something is paused:**
- A release starts it again: a `v*` tag makes `deploy.sh` run `up -d`, which starts a stopped stack. Don't tag
  while you want a stack paused (prod only deploys after your approval anyway).
- Shutting down the whole machine (the LXC from Proxmox, the VPS from netcup) is fine too: after boot, every
  stack that was running comes back by itself, except one you stopped with `docker compose stop` first.

## 8. Troubleshooting

### 8.1 The release workflow

| Where it stops | Message | Cause and fix |
|---|---|---|
| Check the tag | `tag must be vMAJOR.MINOR.PATCH` | delete the tag (`git push --delete origin <tag>`), tag again like `v0.12.1` |
| Scan the image | Trivy lists CVEs | a HIGH/CRITICAL fix exists: update the dependency (`cargo update -p …`) or the base images in `backend/Dockerfile`, merge, tag a new patch release |
| Tailscale step | `failed to exchange JWT … status 403 … Unauthorized` | the credential's **Subject** doesn't match the token: this repo uses the immutable format (setup 1.6, `repo:emiran0@…/idlecrafter@…:environment:*`); or `TS_OIDC_CLIENT_ID`/`TS_OIDC_AUDIENCE` are wrong. Tailscale → Trust credentials → **View** shows the last errors |
| Tailscale step | `requested tags … are invalid or not permitted` | the credential lacks tag `ci`, or the tag doesn't exist (setup 1.4) |
| Deploy | `ssh: connect … timed out` | the grant for `tag:ci` → host IP `tcp:22` is missing, or the host's 100.x IP changed (update the grant) |
| Deploy | `Host key verification failed` | `DEPLOY_KNOWN_HOSTS` doesn't match: redo setup 2.2 (the name at the start must equal `DEPLOY_HOST`); happens after a host reinstall |
| Deploy | `Permission denied (publickey)` | wrong private key in the environment, or `authorized_keys` not 600/owned by deploy, or `AllowUsers` excludes deploy |
| Deploy | `refused: …` | the command reached `deploy.sh` but wasn't valid (should never happen from CI) |
| Deploy | `denied` / `manifest unknown` on pull | the package is private (setup 2.7) or the image push failed |
| Deploy | `postgres … is unhealthy` right after `Started` | Postgres can't read its config: `postgres/postgresql.conf` must be mode 644 (`chmod 644`); `docker compose logs postgres` says `Permission denied` |
| Deploy | `no pg_hba.conf entry for host "172.31.250.3"…` (API restarts) | Postgres's very first start crashed (e.g. the config wasn't readable) after creating its files but before allowing network logins, and later starts skip that setup. If the database is still empty: `docker compose down && docker volume rm <project>_pgdata`, re-run. Never on a database with data |
| Deploy | `failed to set up container networking: Address already in use` | staging only: an older `compose.yml` without `ip_range`; copy the current one and recreate the network (`docker compose down`, no `-v`) |
| Deploy | `ROLLBACK FAILED: v0.12.0 …` on the very first deploys | the `.env`'s starting `IMAGE_TAG` was never published; harmless when nothing ran before; set `IMAGE_TAG` to a published release |
| Deploy | `api restarted N times; last logs: …` | the new release can't start; the log lines say why (usually a missing/invalid `.env` value: `config: <VAR>: …`). It already rolled back. Fix the `.env`, re-run the job |
| Deploy | `ROLLBACK FAILED` | the previous release didn't come back either: on the host, `deploy.sh status`, `docker compose logs api`; usually Postgres or the `.env` |
| Smoke test | `curl: (28)` / `(7)` | grant `tag:ci` → `tag:staging` `tcp:443` missing; the sidecar isn't on the tailnet (8.2); HTTPS certificates off (setup 1.3) |
| deploy prod | waiting | it waits for you: **Review deployments** → **Approve and deploy** |

### 8.2 Staging sidecar

- **`idlecrafter-staging` doesn't appear in Machines:** `cd /opt/idlecrafter && sudo docker compose logs tailscale`.
  `invalid key` / `key expired` / `already used`: make a new auth key (setup 1.7), put it in `.env`,
  `sudo docker compose rm -sf tailscale && sudo docker volume rm idlecrafter-staging_tailscale-state && sudo -u deploy docker compose up -d`
  (delete the old `idlecrafter-staging` machine in the console first, or the new one is named `-1`).
- **HTTPS error in the browser:** HTTPS certificates must be enabled (setup 1.3); the first request after a fresh start can
  take ~30 s while the certificate is issued.
- **Your iPhone can't reach staging:** Tailscale must be on on the phone, and the app must be built with the
  Staging scheme.

### 8.3 Backups

| Message | Cause and fix |
|---|---|
| `service "postgres" is not running` | prod is stopped or down |
| `401` / `unexpected HTTP response (401)` | wrong REST password in `restic.env` |
| `wrong password or no key found` | wrong `RESTIC_PASSWORD` |
| `dial tcp: lookup docker-lxc` / `connection refused` | name doesn't resolve (use the full ts.net name or the 100.x IP) or the REST server/port is down on the LXC |
| `repository is already locked` | an earlier run died: on the LXC, `docker run --rm -v /srv/restic/idlecrafter:/repo -e RESTIC_REPOSITORY=/repo -e RESTIC_PASSWORD_FILE=/p -v /root/.idlecrafter-restic:/p:ro restic/restic:0.20.0 unlock` |
| `-- No entries --` from journalctl | add `sudo` |

**Restoring prod for real** (data loss, not a drill): stop the API (`cd /opt/idlecrafter && sudo docker compose stop api`),
fetch the dump (`sudo -u deploy docker run --rm --network host --env-file backup/restic.env restic/restic:0.20.0 dump latest /idlecrafter.dump > /tmp/restore.dump`),
then `sudo docker compose exec -T postgres pg_restore -U idlecrafter -d idlecrafter --clean --if-exists --no-owner < /tmp/restore.dump`,
`sudo docker compose start api`, `rm /tmp/restore.dump`. Practise it on staging first.

### 8.4 Hosts

- **Docker LXC lost Tailscale after a Proxmox change:** check the two TUN lines in `/etc/pve/lxc/<id>.conf` (setup 1.1),
  reboot the LXC, `tailscale status`.
- **VPS rebooted, Dozzle doesn't show it:** `cd /opt/idlecrafter/ops && sudo docker compose up -d` (setup 5.2).
- **Disk full** (Beszel alert): `docker system df`, `sudo docker image prune -a` removes images no container uses, old
  releases included; a later `rollback` then simply downloads the previous image again. Docker logs are already
  capped (5 × 20 MB per container).

### 8.5 Database

- **Connections refused after a `.env` change:** see 8.6.
- **Postgres major upgrade (17 → 18):** never just change the image tag (the data format differs). Backup, start a
  new volume on the new version, `pg_restore` into it. Plan it as its own release.

### 8.6 Changing the database password

`POSTGRES_PASSWORD` only sets the password when the data volume is first created. To change it later, first change it
inside Postgres, then in `.env`:
```bash
cd /opt/idlecrafter
sudo docker compose exec postgres psql -U idlecrafter -d idlecrafter -c "ALTER USER idlecrafter PASSWORD '<new hex password>';"
sudo -u deploy nano .env          # same new value in POSTGRES_PASSWORD
sudo -u deploy docker compose up -d
```
