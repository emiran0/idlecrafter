# Deploy: first-time setup

The runbook for INFRA §10 (D52). Do this once; after that, every `v*` tag deploys staging by itself
and prod after you approve it in GitHub (Actions → the release run → **Review deployments**).

```
deploy/
├── compose.prod.yml        → VPS:          /opt/idlecrafter/compose.yml
├── compose.staging.yml     → Docker LXC:   /opt/idlecrafter/compose.yml
├── deploy.sh               → both hosts:   /opt/idlecrafter/deploy.sh   (the CI key's forced command)
├── env/*.env.example       → both hosts:   /opt/idlecrafter/.env        (mode 600)
├── postgres/               → both hosts:   /opt/idlecrafter/postgres/postgresql.conf (staging: the .staging file)
├── tailscale/serve.json    → Docker LXC:   /opt/idlecrafter/tailscale/serve.json
├── caddy/idlecrafter.caddy → VPS Caddy: the site block in its Caddyfile (6.6, D54)
├── backup/                 → VPS: backup.sh + systemd/; Docker LXC: restore-drill.sh, prune.sh
├── vps/                    → VPS:          /opt/idlecrafter/ops/ (Dozzle agent, optional health push)
└── home/compose.yml        → Docker LXC:   /opt/idlecrafter-ops/compose.yml (restic REST server + Dozzle UI)
```

## 1. Tailscale (admin console)

Everything here happens at https://login.tailscale.com/admin (the "admin console"). You need to be the tailnet
Owner or an Admin. Do the steps in order.

The layout this runbook assumes:

| Machine | On the tailnet? | Runs |
|---|---|---|
| VPS `rezflix-relay` | yes (your device) | prod stack, Dozzle agent |
| Docker LXC on Proxmox | **yes, from step 1.1** (your device) | staging stack, restic backup server, Dozzle UI |
| Tailscale LXC | yes | your subnet router (unchanged) |
| Raspberry Pi | yes | Pi-hole, NPM, Uptime Kuma (optional for now) |
| Proxmox host | no | nothing to do |

Only two **tags** are used, and only for things CI or the stack create: `tag:ci` (a GitHub Actions run, for a few
minutes) and `tag:staging` (the staging stack's sidecar). Your existing machines are **not** tagged: a tagged
machine stops being "yours" and loses the access your rules give your own devices (the VPS would, for example,
stop reaching anything at home it relays to today). CI's access is pinned to the two hosts' Tailscale IPs instead.

### 1.1 Put the Docker LXC on the tailnet

An LXC needs the host's TUN device for Tailscale. Your Tailscale LXC already has this, so you can copy it.

1. On the **Proxmox host** shell, look at your Tailscale LXC's config (`/etc/pve/lxc/<its id>.conf`) and copy its
   two `lxc.` lines into the Docker LXC's config (`/etc/pve/lxc/<docker lxc id>.conf`). They normally are:
   ```
   lxc.cgroup2.devices.allow: c 10:200 rwm
   lxc.mount.entry: /dev/net/tun dev/net/tun none bind,create=file
   ```
   Then restart the Docker LXC (Proxmox UI → the LXC → **Reboot**). Nothing is installed on the host.
2. In the **Docker LXC** shell: install Tailscale with the official script and log in:
   ```bash
   curl -fsSL https://tailscale.com/install.sh | sh
   sudo tailscale up --hostname=docker-lxc
   ```
   Open the printed URL, log in as yourself. Don't pass `--accept-routes` (the LXC is already on your LAN).
3. In the admin console open **Machines**, find `docker-lxc` and the VPS, and for each click **⋮** →
   **Disable key expiry** (servers shouldn't log out every few months).

### 1.2 Write down four values

- **Tailnet name**: **DNS** page, under **Tailnet DNS name** (like `tail1234.ts.net`).
  Staging will be `https://idlecrafter-staging.tail1234.ts.net`.
- **VPS_IP** and **LXC_IP**: **Machines**, the `100.x.y.z` address of `rezflix-relay` and of `docker-lxc`.
- **Your login name**: **Users** page, the email shown for you (for example `you@gmail.com`, or
  `name@github` if you sign in with GitHub). It goes into the policy's tests (1.5). The policy lives only in
  Tailscale, not in this repo.

### 1.3 Turn on MagicDNS and HTTPS certificates

1. Open **DNS**.
2. If MagicDNS is off, click **Enable MagicDNS**.
3. Scroll to **HTTPS Certificates** and click **Enable HTTPS**, then confirm.
   Certificates are logged publicly (Certificate Transparency), so machine names like `idlecrafter-staging`
   become public. Nothing else does.

### 1.4 Create the two tags

1. Open **Access controls**. At the top, switch to **Visual editor** (if it opens in the JSON editor).
2. **Tags** tab → **Create tag**. **Tag name**: `ci` (no `tag:` prefix). Leave **Tag owner** empty.
   Optional **Note**: `GitHub Actions release runs`. Click **Save tag**.
3. Again for `staging` (note: `IdleCrafter staging sidecar`).

JSON equivalent (JSON editor), inside the top-level object:
```jsonc
"tagOwners": {
  "tag:ci":      [],
  "tag:staging": []
},
```

### 1.5 Replace "allow everything" with explicit rules

A new tailnet starts with one rule that lets **every device reach every device on every port**. Rules only
ever *add* access, so as long as that rule exists, a CI run could reach everything.

Open **Access controls** → **JSON editor**. Find the allow-all entry in `"grants"`
(`{"src": ["*"], "dst": ["*"], "ip": ["*"]}`) or, on older tailnets, in `"acls"`
(`{"action": "accept", "src": ["*"], "dst": ["*:*"]}`), delete it, and make the `"grants"` list read as below,
with your values from 1.2 (keep the quotes):

```jsonc
"grants": [
  // Your own devices (everything logged in as you: Mac, iPhone, VPS, LXCs, Pi) reach
  // everything, as before, including your subnet routes and the staging sidecar.
  { "src": ["autogroup:member"], "dst": ["*"], "ip": ["*"] },

  // GitHub Actions: SSH to the two deploy hosts, and HTTPS to the staging sidecar for the
  // release's smoke test (GET /readyz). Nothing else.
  { "src": ["tag:ci"], "dst": ["VPS_IP", "LXC_IP"], "ip": ["tcp:22"] },
  { "src": ["tag:ci"], "dst": ["tag:staging"], "ip": ["tcp:443"] }
],

// Checked on every save: a change that would lock you out or open CI up is refused.
"tests": [
  { "src": "YOUR_LOGIN_NAME", "accept": ["VPS_IP:22", "LXC_IP:22", "LXC_IP:8000"] },
  { "src": "tag:ci", "accept": ["VPS_IP:22", "LXC_IP:22", "tag:staging:443"], "deny": ["VPS_IP:80", "LXC_IP:8000"] }
],
```

If the policy already has a `"tests"` list, add these two entries to it. Click **Save**. If a test fails the
console shows which one and saves nothing: fix it and save again.

If **Machines** shows other **tagged** devices of yours (a tag badge under the name, for example on the
Tailscale LXC), they were already outside "your devices" and only reached what the allow-all rule gave them. If
one of them needs to start connections (not just answer them), add a rule for it, e.g.
`{ "src": ["tag:router"], "dst": ["*"], "ip": ["*"] }` to keep it exactly as before.

### 1.6 CI identity (no secret stored in GitHub)

1. Open **Settings** → **Trust credentials** (left menu; direct link
   https://login.tailscale.com/admin/settings/trust-credentials).
2. Click **Credential** → **OpenID Connect**.
3. **Issuer**: choose **GitHub** from the dropdown (if it isn't listed, choose **Custom issuer** and enter
   `https://token.actions.githubusercontent.com`).
4. **Subject**: what GitHub puts in the token's `sub` claim, ending in `:environment:*`. This repository uses
   GitHub's *immutable* subject format (owner and repository IDs included), so it is:
   `repo:emiran0@142797826/idlecrafter@1483607680:environment:*`
   To check the format for a repository: `gh api repos/emiran0/idlecrafter/actions/oidc/customization/sub`
   prints `sub_claim_prefix`; the subject is that prefix + `:environment:*`. (With the older format it would be
   `repo:emiran0/idlecrafter:environment:*`; a mismatch fails the deploy with a 403 at the Tailscale step.)
   (only jobs of this repository that run in a GitHub *environment*, i.e. the deploy jobs, can use it).
5. **Custom claims**: leave empty.
6. **Scopes**: under **Keys**, tick **Auth Keys** → **Write**. Nothing else.
7. **Tags**: add `tag:ci` (the only tag CI nodes may get).
8. Click **Generate credential**.
9. The console shows a **Client ID** and an **Audience** (`api.tailscale.com/…`). Neither is a secret. Copy both:
   they become the GitHub variables `TS_OIDC_CLIENT_ID` and `TS_OIDC_AUDIENCE` (step 2).
   You can find them again later: **Trust credentials** → the row's **⋮** → **View**.

CI nodes are ephemeral: they disappear from **Machines** shortly after the job ends.

### 1.7 Auth key for the staging sidecar

1. Open **Settings** → **Keys** → **Generate auth key**.
2. **Description**: `idlecrafter staging sidecar`.
3. **Reusable**: **off**. The key is used once; the container then keeps its identity in its state volume
   (`tailscale-state`), so restarts and redeploys don't need it again.
4. **Expiration**: leave the default (90 days). It only limits how long the key can be *used*; the sidecar stays
   connected afterwards.
5. **Ephemeral**: **off** (staging is long-running).
6. **Pre-approved**: **on** (only matters if device approval is enabled on your tailnet).
7. **Tags**: turn on and pick `tag:staging`.
8. Click **Generate key**, copy the `tskey-auth-…` value now (it is shown only once) and put it in the staging
   `.env` as `TS_AUTHKEY=` (step 3). Treat it like a password.

If you ever delete the `tailscale-state` volume, generate a new key the same way and remove the old
`idlecrafter-staging` machine from **Machines** first, otherwise the new one becomes `idlecrafter-staging-1`.

## 2. GitHub (deploy keys, environments, variables)

Everything here happens on your Mac and at https://github.com/emiran0/idlecrafter. The release workflow only
exists once the Phase 12 PR is merged; you can do all of step 2 before that.

What you end up with:

| Where | Name | Value |
|---|---|---|
| repository variable | `TS_OIDC_CLIENT_ID` | Client ID from step 1.6 |
| repository variable | `TS_OIDC_AUDIENCE` | Audience from step 1.6 |
| `staging` variable | `DEPLOY_HOST` | `docker-lxc` |
| `staging` variable | `DEPLOY_KNOWN_HOSTS` | the `ssh-keyscan` line for `docker-lxc` (2.2) |
| `staging` variable | `STAGING_URL` | `https://idlecrafter-staging.<tailnet>.ts.net` |
| `staging` secret | `DEPLOY_SSH_KEY` | private key `ci-staging` (2.1) |
| `production` variable | `DEPLOY_HOST` | `rezflix-relay` |
| `production` variable | `DEPLOY_KNOWN_HOSTS` | the `ssh-keyscan` line for `rezflix-relay` (2.2) |
| `production` secret | `DEPLOY_SSH_KEY` | private key `ci-prod` (2.1) |

Variables are visible to anyone with access to the repo settings and in logs; only `DEPLOY_SSH_KEY` is secret.

### 2.1 Make the two deploy keys (on your Mac)

One key pair per host, without a passphrase (CI can't type one). The private halves go to GitHub, the public
halves to the hosts in step 3.
```bash
mkdir -m 700 ~/idlecrafter-deploy-keys && cd ~/idlecrafter-deploy-keys
ssh-keygen -t ed25519 -N '' -C ci-deploy-staging -f ci-staging
ssh-keygen -t ed25519 -N '' -C ci-deploy-prod -f ci-prod
ls    # ci-staging  ci-staging.pub  ci-prod  ci-prod.pub
```
`ci-staging` / `ci-prod` are the private keys (start with `-----BEGIN OPENSSH PRIVATE KEY-----`);
the `.pub` files are the public keys (one line starting with `ssh-ed25519`).

### 2.2 Record the hosts' SSH fingerprints (on your Mac, on the tailnet)

CI refuses to connect to a host whose key doesn't match this, so a spoofed host can't receive the deploy.
```bash
ssh-keyscan -t ed25519 docker-lxc
ssh-keyscan -t ed25519 rezflix-relay
```
Each prints one line like `docker-lxc ssh-ed25519 AAAAC3Nz…` (ignore lines starting with `#`). The name at the
start must be exactly what `DEPLOY_HOST` will be. If a command prints nothing, check `ssh you@docker-lxc` works
from your Mac first (and that SSH runs on the LXC: `sudo apt install openssh-server`).

### 2.3 Repository variables for the Tailscale login

1. Repo → **Settings** (top tab) → left menu **Secrets and variables** → **Actions**.
2. Open the **Variables** tab → **New repository variable**.
3. **Name** `TS_OIDC_CLIENT_ID`, **Value** the Client ID from step 1.6 → **Add variable**.
4. Again: **Name** `TS_OIDC_AUDIENCE`, **Value** the Audience (looks like `api.tailscale.com/…`) → **Add variable**.

### 2.4 The `staging` environment

1. Repo → **Settings** → left menu **Environments** → **New environment**. **Name** `staging` →
   **Configure environment**.
2. **Deployment branches and tags**: change **No restriction** to **Selected branches and tags** →
   **Add deployment branch or tag rule** → **Ref type** **Tag**, **Name pattern** `v*` → **Add rule**.
   (Only release tags can deploy.)
3. Leave **Required reviewers** off (staging deploys by itself).
4. **Environment secrets** → **Add environment secret**: **Name** `DEPLOY_SSH_KEY`, **Value** the whole content
   of `ci-staging` (`cat ~/idlecrafter-deploy-keys/ci-staging | pbcopy`, then paste; keep the BEGIN/END lines)
   → **Add secret**.
5. **Environment variables** → **Add environment variable**, three times:
   - `DEPLOY_HOST` = `docker-lxc`
   - `DEPLOY_KNOWN_HOSTS` = the `docker-lxc ssh-ed25519 …` line from 2.2
   - `STAGING_URL` = `https://idlecrafter-staging.<tailnet>.ts.net` (no trailing slash)

### 2.5 The `production` environment

1. **Environments** → **New environment** → **Name** `production` → **Configure environment**.
2. **Required reviewers**: tick it, type `emiran0`, select yourself. Leave **Prevent self-review** **unticked**
   (you are the only reviewer, so you approve your own releases). **Wait timer**: leave off.
3. **Deployment branches and tags**: as in 2.4 (**Selected branches and tags**, tag rule `v*`).
4. If **Allow administrators to bypass configured protection rules** is shown, untick it, so even you go through
   the approval button.
5. **Environment secrets**: `DEPLOY_SSH_KEY` = the whole content of `ci-prod`.
6. **Environment variables**: `DEPLOY_HOST` = `rezflix-relay`, `DEPLOY_KNOWN_HOSTS` = the `rezflix-relay …` line
   from 2.2. (No `STAGING_URL` here.)

### 2.6 Keep the keys safe

Store `ci-staging` and `ci-prod` (the private keys) in your password manager. Keep the files on the Mac until
the SSH test in step 3.6 has passed, then delete them:
`rm ~/idlecrafter-deploy-keys/ci-staging ~/idlecrafter-deploy-keys/ci-prod`. Keep the `.pub` files.
If a private key ever leaks: remove its line from the host's `authorized_keys`, make a new pair, update the secret.

### 2.7 After the first release: make the image public

The first `v*` tag publishes `ghcr.io/emiran0/idlecrafter-api` as a **private** package, so the hosts can't pull it
until you change that (the first deploy fails with a pull error and nothing changes on the host).
1. Your GitHub profile → **Packages** tab → `idlecrafter-api`.
2. **Package settings** (right side) → **Danger Zone** → **Change visibility** → **Public**, type the name to confirm.
3. Re-run the failed jobs: Actions → the release run → **Re-run failed jobs**.

## 3. The deploy user and stack folder on each host

Same idea on both hosts: a user `deploy` that can run Docker, a folder `/opt/idlecrafter` with the stack files and
its `.env`, and the CI key from step 2.1 allowed to run **only** `deploy.sh`. Do 3.1 once, then 3.2–3.4 on the
Docker LXC and 3.5 on the VPS. Commands with `sudo` run on the host (Proxmox console or `ssh you@docker-lxc` /
`ssh you@rezflix-relay`); the `scp` lines run on your Mac.

### 3.1 Check both hosts (on each host)
```bash
docker compose version        # must print "Docker Compose version v2…"
getent group docker           # the group exists
which flock sed               # both present (util-linux, sed)
```
If `docker compose` is missing: `sudo apt install docker-compose-plugin`.

### 3.2 Docker LXC: create the user and folder
```bash
sudo useradd --create-home --shell /bin/bash --groups docker deploy
sudo install -d -o deploy -g deploy -m 755 /opt/idlecrafter
sudo install -d -o deploy -g deploy -m 750 /opt/idlecrafter/postgres /opt/idlecrafter/tailscale
```
The folder is 755 so your own login can `cd` into it for the everyday commands (7.7); the files with secrets
(`.env`, `backup/restic.env`) are 600 and stay readable only by `deploy`. If you made it 750 earlier:
`sudo chmod 755 /opt/idlecrafter`.
`useradd` gives `deploy` no password, so nobody can log in as it with one; only the CI key will work, and only
for `deploy.sh`. Being in the `docker` group is root-equivalent, which is exactly why the key is pinned.

### 3.3 Docker LXC: copy the stack files

On your **Mac**, from the repository folder (`cd ~/vault/idlecrafter`), copy the files to your home folder on the
LXC (replace `you` with your login there):
```bash
scp deploy/compose.staging.yml deploy/deploy.sh deploy/postgres/postgresql.staging.conf deploy/tailscale/serve.json ~/idlecrafter-deploy-keys/ci-staging.pub you@docker-lxc:/tmp/
```
On the **Docker LXC**, move them into place:
```bash
cd /tmp
sudo install -o deploy -g deploy -m 640 compose.staging.yml /opt/idlecrafter/compose.yml
sudo install -o deploy -g deploy -m 750 deploy.sh /opt/idlecrafter/deploy.sh
sudo install -o deploy -g deploy -m 644 postgresql.staging.conf /opt/idlecrafter/postgres/postgresql.conf
sudo install -o deploy -g deploy -m 640 serve.json /opt/idlecrafter/tailscale/serve.json
```
Then the `.env` (the one with your sidecar key from step 1.7):
```bash
sudo -u deploy nano /opt/idlecrafter/.env
```
Paste this, fill the three empty values (run `openssl rand -hex 32` twice for the two secrets) and your tailnet
name, save with **Ctrl+O**, **Enter**, quit with **Ctrl+X**:
```
IMAGE_TAG=v0.12.0
POSTGRES_PASSWORD=
IP_HASH_SECRET=
PUBLIC_BASE_URL=https://idlecrafter-staging.<tailnet>.ts.net
TS_AUTHKEY=tskey-auth-...
RUST_LOG=info
```
```bash
sudo chmod 600 /opt/idlecrafter/.env
ls -la /opt/idlecrafter    # everything owned by deploy; .env is -rw-------
```
If you already made `.env` as root earlier, give it to deploy: `sudo chown deploy:deploy /opt/idlecrafter/.env`.

### 3.4 Docker LXC: allow the CI key, pinned to deploy.sh
```bash
sudo install -d -o deploy -g deploy -m 700 /home/deploy/.ssh
echo "command=\"/opt/idlecrafter/deploy.sh\",no-port-forwarding,no-agent-forwarding,no-pty,no-X11-forwarding $(cat /tmp/ci-staging.pub)" | sudo tee /home/deploy/.ssh/authorized_keys
sudo chown deploy:deploy /home/deploy/.ssh/authorized_keys && sudo chmod 600 /home/deploy/.ssh/authorized_keys
rm /tmp/compose.staging.yml /tmp/deploy.sh /tmp/postgresql.staging.conf /tmp/serve.json /tmp/ci-staging.pub
```
The file now holds one line: `command="/opt/idlecrafter/deploy.sh",no-port-forwarding,… ssh-ed25519 AAAA… ci-deploy-staging`.
If your SSH server limits logins (`grep -i allowusers /etc/ssh/sshd_config` prints a line), add `deploy` to that
line and `sudo systemctl reload ssh`.

### 3.5 VPS: the same, with the prod files

On the **VPS**:
```bash
sudo useradd --create-home --shell /bin/bash --groups docker deploy
sudo install -d -o deploy -g deploy -m 755 /opt/idlecrafter
sudo install -d -o deploy -g deploy -m 750 /opt/idlecrafter/postgres
```
(755 for the same reason as on the LXC; if you made it 750 earlier: `sudo chmod 755 /opt/idlecrafter`.)
On your **Mac**:
```bash
scp deploy/compose.prod.yml deploy/deploy.sh deploy/postgres/postgresql.conf ~/idlecrafter-deploy-keys/ci-prod.pub you@rezflix-relay:/tmp/
```
On the **VPS**:
```bash
cd /tmp
sudo install -o deploy -g deploy -m 640 compose.prod.yml /opt/idlecrafter/compose.yml
sudo install -o deploy -g deploy -m 750 deploy.sh /opt/idlecrafter/deploy.sh
sudo install -o deploy -g deploy -m 644 postgresql.conf /opt/idlecrafter/postgres/postgresql.conf
docker network inspect caddy_default -f '{{range .IPAM.Config}}{{.Subnet}}{{end}}'   # e.g. 172.18.0.0/16: note it
sudo -u deploy nano /opt/idlecrafter/.env
```
Paste and fill:
```
IMAGE_TAG=v0.12.0
POSTGRES_PASSWORD=
IP_HASH_SECRET=
PUBLIC_BASE_URL=https://idlecrafter.rezflixtv.com
TRUSTED_PROXIES=<the subnet printed above>
SMTP_HOST=smtp.resend.com
SMTP_PORT=2465
SMTP_TLS=
SMTP_USER=resend
SMTP_PASSWORD=<a Resend API key>
MAIL_FROM="IdleCrafter <noreply@rezflixtv.com>"
RUST_LOG=info
```
- `POSTGRES_PASSWORD`, `IP_HASH_SECRET`: `openssl rand -hex 32` each, **different** from staging's.
- `PUBLIC_BASE_URL` is the public address Caddy serves (6.6, D54); icon URLs are built from it.
- `SMTP_PASSWORD`: create a separate key for prod in Resend (**API Keys** → **Create API Key**, permission
  **Sending access**, domain `rezflixtv.com`), not the one in your Mac's `.env`, so either can be revoked alone.
- `SMTP_PORT=2465` (implicit TLS; leave `SMTP_TLS` empty): the VPS blocks outgoing 25, 465 and 587, so mail
  only gets out on Resend's alternative ports 2465 and 2587. With 465 or 587 every code mail fails with
  `relay timed out` after 20 s. To check a host: `for p in 465 587 2465 2587; do timeout 5 bash -c
  "</dev/tcp/smtp.resend.com/$p" && echo "$p open" || echo "$p blocked"; done`.

Then lock it down and allow the prod key:
```bash
sudo chmod 600 /opt/idlecrafter/.env
sudo install -d -o deploy -g deploy -m 700 /home/deploy/.ssh
echo "command=\"/opt/idlecrafter/deploy.sh\",no-port-forwarding,no-agent-forwarding,no-pty,no-X11-forwarding $(cat /tmp/ci-prod.pub)" | sudo tee /home/deploy/.ssh/authorized_keys
sudo chown deploy:deploy /home/deploy/.ssh/authorized_keys && sudo chmod 600 /home/deploy/.ssh/authorized_keys
rm /tmp/compose.prod.yml /tmp/deploy.sh /tmp/postgresql.conf /tmp/ci-prod.pub
```
Same `AllowUsers` check as in 3.4.

### 3.6 Test both (on your Mac)

This is exactly what CI will do, so it proves the key, the pinning and the script together:
```bash
ssh -i ~/idlecrafter-deploy-keys/ci-staging deploy@docker-lxc status
ssh -i ~/idlecrafter-deploy-keys/ci-prod deploy@rezflix-relay status
```
Each should print `tag: v0.12.0`, `previous: none` and an empty container table (nothing runs until the first
release). Then check the pinning holds:
```bash
ssh -i ~/idlecrafter-deploy-keys/ci-staging deploy@docker-lxc 'ls /'      # → "refused: malformed command"
ssh -i ~/idlecrafter-deploy-keys/ci-staging deploy@docker-lxc             # → refused, no shell
```
If both are refused, delete the private keys from the Mac (step 2.6). The first real deploy happens with the first
release (step 6); after that you can also run `sudo -u deploy /opt/idlecrafter/deploy.sh status` on a host, and
`deploy.log` next to the script records every deploy and rollback. `deploy.sh rollback` returns to the release
before the last one.

**Migrations and rollback.** The API tolerates migrations newer than itself (D52), so a rollback after a
migrating release still starts. That only holds if every migration stays backward compatible for one release
(BACKEND §5): add columns and tables first, remove or rename them in a later release.

## 4. Backups (VPS → Docker LXC) and Dozzle

The Docker LXC runs a second, small stack next to staging: the restic **REST server** (where backups land) and
the **Dozzle** log viewer. Staging and its backups then share one LXC, so keep the backup folder on storage you
also protect otherwise (a separate Proxmox disk mounted into the LXC, or include the LXC in Proxmox backups).

### 4.1 Ops stack on the Docker LXC
```bash
sudo install -d -m 755 /opt/idlecrafter-ops /srv/restic
# copy deploy/home/compose.yml to /opt/idlecrafter-ops/compose.yml, then:
cd /opt/idlecrafter-ops
# Compose reads these on every command (up, exec, logs…), so they live in .env next to compose.yml:
printf 'RESTIC_DATA_DIR=/srv/restic\nVPS_AGENT=rezflix-relay:7007\n' | sudo tee .env
sudo docker compose up -d
sudo docker compose exec rest-server create_user idlecrafter     # asks for a password twice
```
For that password, run `openssl rand -hex 24` and keep the result in your password manager: it goes into the
VPS's `restic.env` in 4.2. If port 8000 is taken on the LXC, add `REST_PORT=8001` (or another free port) to the
same `.env` before `up -d`.
Portainer will show it as another external stack. Dozzle's login: create `/opt/idlecrafter-ops/dozzle/users.yml`
as described at https://dozzle.dev/guide/authentication, then `docker compose restart dozzle`; open
`http://docker-lxc:8888` from any of your devices.

### 4.2 Nightly backup on the VPS

`REST_PORT` below is the REST server's port on the Docker LXC: `8000` by default, or what you set as
`REST_PORT=` in `/opt/idlecrafter-ops/.env` (use the left-hand number of its `ports:` line if you edited the file).

**a. Can the VPS reach the backup server?** On the **VPS**:
```bash
curl -s -o /dev/null -w '%{http_code}\n' http://docker-lxc:REST_PORT/
```
`401` is right (reachable, wants a password). `000` means not reachable: check that `docker-lxc` resolves
(`ping docker-lxc`; otherwise use `docker-lxc.<tailnet>.ts.net` or `LXC_IP` everywhere below) and that the
container runs (`docker compose ps` in `/opt/idlecrafter-ops` on the LXC).

**b. Copy the files.** On your **Mac**, from the repository folder:
```bash
scp deploy/backup/backup.sh deploy/backup/systemd/idlecrafter-backup.service deploy/backup/systemd/idlecrafter-backup.timer you@rezflix-relay:/tmp/
```
On the **VPS**:
```bash
sudo install -d -o deploy -g deploy -m 700 /opt/idlecrafter/backup
sudo install -o deploy -g deploy -m 750 /tmp/backup.sh /opt/idlecrafter/backup/backup.sh
sudo install -m 644 /tmp/idlecrafter-backup.service /tmp/idlecrafter-backup.timer /etc/systemd/system/
rm /tmp/backup.sh /tmp/idlecrafter-backup.service /tmp/idlecrafter-backup.timer
```

**c. The repository settings.** Make the encryption password first (`openssl rand -hex 32`) and save it in your
password manager as "IdleCrafter restic repository password": **without it the backups can never be read**.
```bash
sudo -u deploy nano /opt/idlecrafter/backup/restic.env
```
Paste two lines, with the REST password from 4.1 and the new encryption password (no quotes, no spaces):
```
RESTIC_REPOSITORY=rest:http://idlecrafter:<REST password from 4.1>@docker-lxc:REST_PORT/idlecrafter/
RESTIC_PASSWORD=<encryption password>
```
```bash
sudo chmod 600 /opt/idlecrafter/backup/restic.env
```

**d. Create the repository now** (one time; proves the address and both passwords):
```bash
sudo -u deploy docker run --rm --network host --env-file /opt/idlecrafter/backup/restic.env restic/restic:0.20.0 init
```
It prints `created restic repository … at rest:http://…`. `Fatal: … 401` means a wrong REST password;
`config file already exists` means it was created before (fine).

**e. Turn on the nightly timer** (03:30 every night):
```bash
sudo systemctl daemon-reload
sudo systemctl enable --now idlecrafter-backup.timer
systemctl list-timers idlecrafter-backup.timer     # shows the next run
```
Until the first release (step 6) prod's database doesn't exist yet, so a run before that fails with
`service "postgres" is not running`: harmless. (`journalctl` needs `sudo` to show a service's log; without it
you only see `-- No entries --`.) After the first prod deploy, run one by hand and check it:
```bash
sudo systemctl start idlecrafter-backup
sudo journalctl -u idlecrafter-backup -n 30 --no-pager     # ends with "backup finished" and a snapshot line
```

### 4.3 Weekly prune (Docker LXC)

The VPS can only *add* backups (append-only). Deleting old ones happens here, where the files live: keep 7 daily,
4 weekly and 6 monthly snapshots.

**a. Copy the script.** On your **Mac**:
```bash
scp deploy/backup/prune.sh you@docker-lxc:/tmp/
```
On the **Docker LXC** (as root, like your prompt `root@docker`):
```bash
install -m 750 /tmp/prune.sh /opt/idlecrafter-ops/prune.sh && rm /tmp/prune.sh
```

**b. The encryption password, for root only.** The same value as `RESTIC_PASSWORD` on the VPS (4.2c):
```bash
install -m 600 /dev/null /root/.idlecrafter-restic
nano /root/.idlecrafter-restic          # paste the password alone on the first line, save, quit
```

**c. Try it once** (with no old snapshots it just lists the one or two it keeps):
```bash
REPO_DIR=/srv/restic/idlecrafter RESTIC_PASSWORD_FILE=/root/.idlecrafter-restic /opt/idlecrafter-ops/prune.sh
```
`ls /srv/restic` must show a folder `idlecrafter` (one folder per REST user); that is `REPO_DIR`.

**d. Every Sunday at 05:00:** `crontab -e` (pick nano if asked), add this line at the end, save:
```
0 5 * * 0 REPO_DIR=/srv/restic/idlecrafter RESTIC_PASSWORD_FILE=/root/.idlecrafter-restic /opt/idlecrafter-ops/prune.sh >> /var/log/idlecrafter-prune.log 2>&1
```

### 4.4 Monthly restore drill (Docker LXC)

Proves the backups can actually be restored: it takes the newest prod snapshot, loads it into a throwaway
database `restore_drill` inside **staging's** Postgres, checks it, and deletes it again. Staging's own data is
never touched. It needs the staging stack running and at least one prod backup, so do it after step 6.

**a. Copy the script.** On your **Mac**:
```bash
scp deploy/backup/restore-drill.sh you@docker-lxc:/tmp/
```
On the **Docker LXC**:
```bash
install -d -o deploy -g deploy -m 700 /opt/idlecrafter/backup
install -o deploy -g deploy -m 750 /tmp/restore-drill.sh /opt/idlecrafter/backup/restore-drill.sh && rm /tmp/restore-drill.sh
sudo -u deploy nano /opt/idlecrafter/backup/restic.env      # the same two lines as on the VPS (4.2c)
chmod 600 /opt/idlecrafter/backup/restic.env
```

**b. Run it** (takes a minute; prints a table row at the end):
```bash
sudo -u deploy /opt/idlecrafter/backup/restore-drill.sh
```
A good run ends with `restore drill: OK` and a line like
`| 2026-12-20 | 1a2b3c4d | 2026-12-20T03:30:12 | 10 | 3 | 3 | 41 | OK |`.
`OK (staging is at migration …)` is also fine: prod and staging were on different releases that day.

**c. Record it.** Paste that line at the end of `deploy/backup/RESTORE_LOG.md` in the repository and commit it.
Put a monthly reminder in your calendar; the drill is manual on purpose, so you see it work.

## 5. Monitoring

### 5.1 Dozzle login (Docker LXC)

Dozzle (from 4.1) asks for a login. Create one user, on the **Docker LXC**:
```bash
cd /opt/idlecrafter-ops
mkdir -p dozzle
docker run --rm amir20/dozzle:v11.6.1 generate emiran --password '<choose a password>' --name 'Emirhan' > dozzle/users.yml
docker compose restart dozzle
```
Open `http://docker-lxc:8888` on your Mac or phone (on the tailnet or your LAN) and log in. You see the LXC's
containers (staging, the backup server, Portainer…).

### 5.2 Dozzle agent on the VPS

So the same Dozzle page also shows the VPS. On your **Mac**:
```bash
scp deploy/vps/compose.ops.yml you@rezflix-relay:/tmp/
```
On the **VPS**:
```bash
sudo install -d -m 755 /opt/idlecrafter/ops
sudo install -m 644 /tmp/compose.ops.yml /opt/idlecrafter/ops/compose.yml && rm /tmp/compose.ops.yml
echo "TAILSCALE_IP=$(tailscale ip -4)" | sudo tee /opt/idlecrafter/ops/.env    # listen on the tailnet address only
cd /opt/idlecrafter/ops && sudo docker compose up -d
sudo docker compose ps          # dozzle-agent: running
```
Back in Dozzle (`http://docker-lxc:8888`), the host menu now lists **rezflix-relay**.
The agent listens only on the VPS's Tailscale address. After a VPS reboot, Docker can start it before
Tailscale is up; the port can't be opened then and the agent stays stopped. If `rezflix-relay` is missing from
Dozzle after a reboot: `cd /opt/idlecrafter/ops && sudo docker compose up -d`. If it doesn't: on the LXC,
`cd /opt/idlecrafter-ops && docker compose logs dozzle | tail` shows why (usually a typo in `VPS_AGENT` in
its `.env`; after fixing it, `docker compose up -d`).

### 5.3 Beszel (existing)

If the VPS and the Docker LXC aren't in Beszel yet, add them the way you added your other machines. Set an alert
on disk usage over 80 % for both (Beszel → the system → the bell icon).

### 5.4 Uptime Kuma (optional, later, on the Pi)

Skip this until you want alerts. When you do, in Kuma (**Add New Monitor**):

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
   The monitor turns green within two minutes once prod runs (step 6).
3. **Backups**: Monitor Type **Push**, Friendly Name `idlecrafter backup`, Heartbeat Interval `90000`
   (25 hours) → **Save**, and on the **VPS**:
   ```bash
   echo 'KUMA_BACKUP_PUSH_URL=http://raspberrypi:3001/api/push/XyZ789' | sudo -u deploy tee /opt/idlecrafter/backup/backup.env
   ```
4. In each monitor, under **Notifications**, tick your notification channel.

## 6. First release

### 6.1 Merge and tag

The release workflow runs from the tagged commit, so the Phase 12 PR must be merged first. On your **Mac**:
```bash
cd ~/vault/idlecrafter && git checkout main && git pull --ff-only
git tag -a v0.12.0 -m "v0.12.0: first self-hosted release"
git push origin v0.12.0
```
Tags must look like `vMAJOR.MINOR.PATCH`; anything else is refused by the workflow.

### 6.2 Watch it

GitHub → **Actions** → **release** → the `v0.12.0` run (or `gh run watch` in Terminal). Three jobs:
1. **build, scan, publish** (10–20 min the first time; later runs are faster).
2. **deploy staging**: on the very first release this fails with a pull error, because the new package starts
   private. Do step 2.7 (make it public), then **Re-run failed jobs**.
3. **deploy prod**: waits with **Review deployments**. Check staging first (6.3), then click
   **Review deployments** → tick **production** → **Approve and deploy**.

### 6.3 Check staging

- Open `https://idlecrafter-staging.<tailnet>.ts.net/readyz` on your Mac or phone: it shows `ready`.
- On the Docker LXC: `sudo -u deploy /opt/idlecrafter/deploy.sh status` shows `tag: v0.12.0` and three
  containers (api, postgres, tailscale) **healthy**/running. In Tailscale's **Machines**, `idlecrafter-staging`
  appears with the `tag:staging` badge.
- iPhone: in Xcode, pick the
  **IdleCrafter (Staging)** scheme (its URL is in `ios/Config/Staging.xcconfig`) and run on your phone (with Tailscale on); register and play a minute.
  Verification codes appear in the staging API log: Dozzle → `idlecrafter-staging-api-1`.

### 6.4 Check prod (after approving)

On the **VPS**:
```bash
sudo -u deploy /opt/idlecrafter/deploy.sh status          # tag: v0.12.0, api healthy
sudo systemctl start idlecrafter-backup                   # first real backup
sudo journalctl -u idlecrafter-backup -n 30 --no-pager    # ends with "backup finished"
```
Then do the restore drill (4.4) and record it. Prod is public once its Caddy block and DNS record exist (6.6).

### 6.5 Later releases

The same three commands with the next number (`v0.12.1`, `v0.13.0`, …). Staging updates by itself; prod waits
for your approval. If a release misbehaves after approval:
```bash
ssh you@rezflix-relay
sudo -u deploy /opt/idlecrafter/deploy.sh rollback        # back to the previous release
```
(`deploy.sh` already rolls back on its own when the new version doesn't become healthy.)

### 6.6 Public domain (D54)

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

### 6.7 Sign in with Apple (D59)

Until these values are set, the button in the app answers "isn't available right now"; everything else works.
Release the server before you install an app version that has the button.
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
| `/opt/idlecrafter/ops/health-push.sh`, `health-push.env` | deploy / root | optional Uptime Kuma push (5.4) |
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
| `/etc/pve/lxc/<id>.conf` (on the **Proxmox host**) | root | the two `lxc.` TUN lines from 1.1 |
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
| `/opt/idlecrafter-ops/dozzle/users.yml` | root | Dozzle login (5.1) |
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
| Tailscale → Settings → Trust credentials | the OIDC credential for GitHub (subject `repo:emiran0/idlecrafter:environment:*`, Auth Keys write, tag `ci`) |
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
| `SMTP_HOST`, `SMTP_PORT`, `SMTP_TLS`, `SMTP_USER` | `smtp.resend.com`, `2465`, empty, `resend` | the VPS blocks 25/465/587 (3.5); `relay timed out` = blocked port |
| `SMTP_PASSWORD` | the prod Resend API key | |
| `MAIL_FROM` | `"IdleCrafter <noreply@rezflixtv.com>"` | keep the quotes |
| `APPLE_CLIENT_ID`, `APPLE_TEAM_ID`, `APPLE_KEY_ID`, `APPLE_PRIVATE_KEY` | from Apple (6.7) | all four, or all empty |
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
| Sign in with Apple key (`.p8`) | both `.env` | Apple lets you download it once: revoke it, make a new one (6.7), update `.env`, `up -d` |
| `ci-staging`, `ci-prod` private keys | GitHub environment secrets | make a new pair (2.1), replace secret and `authorized_keys` |
| Dozzle password | `dozzle/users.yml` | regenerate (5.1) |
| Tailscale sidecar auth key | staging `.env` | one-time; make a new one only when re-creating the sidecar |

### 7.6 Ports

| Host | Port | Service | Reachable from |
|---|---|---|---|
| VPS | 22 | SSH | you, `tag:ci` (tailnet) |
| VPS | 7007 (tailnet IP only) | Dozzle agent | your devices (tailnet) |
| VPS | none | API, Postgres | only Docker networks; the public route is Caddy's 443 (6.6) |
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
Mac and `install` it over the old one with the same owner and mode as in 7.1/7.2, as in step 3. Compose changes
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
With the optional health push (5.4), stop and start `idlecrafter-health.timer` the same way, or Kuma reports prod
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
| Tailscale step | `failed to exchange JWT … status 403 … Unauthorized` | the credential's **Subject** doesn't match the token: this repo uses the immutable format (1.6, `repo:emiran0@…/idlecrafter@…:environment:*`); or `TS_OIDC_CLIENT_ID`/`TS_OIDC_AUDIENCE` are wrong. Tailscale → Trust credentials → **View** shows the last errors |
| Tailscale step | `requested tags … are invalid or not permitted` | the credential lacks tag `ci`, or the tag doesn't exist (1.4) |
| Deploy | `ssh: connect … timed out` | the grant for `tag:ci` → host IP `tcp:22` is missing, or the host's 100.x IP changed (update the grant) |
| Deploy | `Host key verification failed` | `DEPLOY_KNOWN_HOSTS` doesn't match: redo 2.2 (the name at the start must equal `DEPLOY_HOST`); happens after a host reinstall |
| Deploy | `Permission denied (publickey)` | wrong private key in the environment, or `authorized_keys` not 600/owned by deploy, or `AllowUsers` excludes deploy |
| Deploy | `refused: …` | the command reached `deploy.sh` but wasn't valid (should never happen from CI) |
| Deploy | `denied` / `manifest unknown` on pull | the package is private (2.7) or the image push failed |
| Deploy | `postgres … is unhealthy` right after `Started` | Postgres can't read its config: `postgres/postgresql.conf` must be mode 644 (`chmod 644`); `docker compose logs postgres` says `Permission denied` |
| Deploy | `no pg_hba.conf entry for host "172.31.250.3"…` (API restarts) | Postgres's very first start crashed (e.g. the config wasn't readable) after creating its files but before allowing network logins, and later starts skip that setup. If the database is still empty: `docker compose down && docker volume rm <project>_pgdata`, re-run. Never on a database with data |
| Deploy | `failed to set up container networking: Address already in use` | staging only: an older `compose.yml` without `ip_range`; copy the current one and recreate the network (`docker compose down`, no `-v`) |
| Deploy | `ROLLBACK FAILED: v0.12.0 …` on the very first deploys | the `.env`'s starting `IMAGE_TAG` was never published; harmless when nothing ran before; set `IMAGE_TAG` to a published release |
| Deploy | `api restarted N times; last logs: …` | the new release can't start; the log lines say why (usually a missing/invalid `.env` value: `config: <VAR>: …`). It already rolled back. Fix the `.env`, re-run the job |
| Deploy | `ROLLBACK FAILED` | the previous release didn't come back either: on the host, `deploy.sh status`, `docker compose logs api`; usually Postgres or the `.env` |
| Smoke test | `curl: (28)` / `(7)` | grant `tag:ci` → `tag:staging` `tcp:443` missing; the sidecar isn't on the tailnet (8.2); HTTPS certificates off (1.3) |
| deploy prod | waiting | it waits for you: **Review deployments** → **Approve and deploy** |

### 8.2 Staging sidecar

- **`idlecrafter-staging` doesn't appear in Machines:** `cd /opt/idlecrafter && sudo docker compose logs tailscale`.
  `invalid key` / `key expired` / `already used`: make a new auth key (1.7), put it in `.env`,
  `sudo docker compose rm -sf tailscale && sudo docker volume rm idlecrafter-staging_tailscale-state && sudo -u deploy docker compose up -d`
  (delete the old `idlecrafter-staging` machine in the console first, or the new one is named `-1`).
- **HTTPS error in the browser:** HTTPS certificates must be enabled (1.3); the first request after a fresh start can
  take ~30 s while the certificate is issued.
- **Your iPhone can't reach staging:** Tailscale must be on on the phone, and the app must use the Staging scheme with
  `API_BASE_URL` set to the ts.net URL.

### 8.3 Backups

| Message | Cause and fix |
|---|---|
| `service "postgres" is not running` | prod isn't deployed yet (before step 6) or is down |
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

- **Docker LXC lost Tailscale after a Proxmox change:** check the two TUN lines in `/etc/pve/lxc/<id>.conf` (1.1),
  reboot the LXC, `tailscale status`.
- **VPS rebooted, Dozzle doesn't show it:** `cd /opt/idlecrafter/ops && sudo docker compose up -d` (5.2).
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
