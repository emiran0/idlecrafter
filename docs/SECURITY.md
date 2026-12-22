# Security

Read this before touching auth, anything economic (gold, items, market), chat, or deployment. The checklists in §5 apply to **every PR**.

## 1. Threat model (short)

| Asset | Threats | Main mitigations |
|---|---|---|
| Accounts | Credential stuffing, brute force, session theft, enumeration, abusive players | Argon2id, rate limits per IP + identifier, generic errors, opaque revocable sessions, refresh rotation with reuse detection, Keychain on device, bans enforced wherever a session is resolved (D47) |
| Economy (gold, items, instances) | Negative or overflowing values, race conditions, replay, market abuse (laundering, scams) | Newtypes, checked math, DB `CHECK`s, row locks + conditional updates, idempotency keys, audit log, market freeze and trade reversal via `admin-cli` (all-or-nothing, D47) |
| Game fairness | Client-side cheating, scripted clients | Server-authoritative engine, deterministic seeds held on the server. App Attest is v2 |
| Chat / social | Spam, abuse, harassment, injection | 300-char limit, control characters stripped, rate limits, verified email to send or report, personal mute (server-side, all devices), reports, global mute/ban via `admin-cli` (D47), moderator message removal, plain-text rendering only |
| Realtime | Token leaks in URLs, socket floods, slow-reader stalls | Single-use 30 s tickets (the access token never goes in a URL), sessions re-checked every heartbeat, per-user and per-instance socket caps, 4 KiB / 30-per-10 s inbound limits, bounded per-socket queues that kick slow readers |
| Infrastructure | Exposed DB, leaked secrets, vulnerable dependencies | DB only on internal networks, secrets in env or files outside git, distroless non-root images, cargo-deny + audit, gitleaks |
| Personal data | Email leaks, log leaks | Emails never in logs, hashed IPs, account deletion, data minimisation |
| Operator tooling | A compromised or careless operator, mistaken bulk changes | No HTTP surface: `admin-cli` needs shell access on the host and the DB credentials (the trust boundary). Every write needs a reason, is audited with operator and request id, and is a dry run unless `--yes`. Grants, revocations and reversals go through the engine (checked, all or nothing). Load tools only delete rows they made (placeholder password hash) |

## 2. Authentication and sessions

- **Register**: username `^[a-z0-9_]{3,20}$` (case-insensitive unique, no `@`), valid email, password 10–128 chars checked against a small common-password list. Usernames on a reserved list (`admin`, `system`, …) are rejected.
- **Login**: `identifier` + `password`. If the identifier contains `@` it's treated as an email, otherwise as a username. The error is always `invalid_credentials`. The server runs a dummy Argon2 verify when the user doesn't exist, so timing doesn't reveal accounts.
- **Throttling** (D32, values in `api::core::config::Limits`): unauthenticated auth endpoints 10/min per IP; login 5/min per identifier, and after 10 failures from one IP each further failure locks that identifier for that IP for 2 s, 4 s, 8 s … up to 15 min (forgotten after a quiet day); 200 created accounts/hour server-wide (failed attempts don't count); refresh 30/min per IP; authenticated endpoints 120/min per user; dev-only `/assets` 600/min per IP; WebSocket upgrades 60/min per IP; chat 5 messages per 10 s per user (plus at most 30 socket frames per 10 s). Password checks on `/me/password` and `DELETE /me` use the same backoff per user. Argon2 runs at most 4 at a time. Limited requests get `429 rate_limited` with `Retry-After`.
- **Tokens**: 32 bytes from the OS random generator, base64url. Only SHA-256 hashes are stored. Access token lasts about 1 h, refresh token 30 days.
- **Refresh rotation**: each refresh issues a new pair and marks the old refresh token rotated. If a rotated token is presented again, the whole family is revoked (theft detection).
- **Logout** revokes the session. **Logout-all**, **password change** and **password reset** revoke every session (password change then returns a fresh pair, D34).
- **Email codes** (verification, reset): 6 digits, hashed with their row id, expire after 15 min, at most 5 attempts, single use, and only the newest code of a purpose works. Sends: 1 per minute and 5 per hour per purpose. Every failure is the same `invalid_code`. Reset responses never say whether the email exists (a throttled forgot-password is silently dropped). A successful reset also marks the email verified.
- **Sign in with Apple** (D59, `auth::apple`): the server checks the identity token itself: RS256 only, against Apple's published keys (cached a day, refetched for an unknown key at most every 30 s), issuer, audience (our bundle id), expiry, issued at most 10 min ago, and a nonce. The app sends Apple only the nonce's SHA-256; the server stores that hash, so each token works once. Refusals are all `403 apple_invalid` (not `401`, which the app reads as an ended session); the reason is only logged. Apple's id and email are never logged, and no Apple tokens are stored.
- **Connecting by email**: an Apple sign-in joins the existing account with the same address only if **both** sides verified it. Otherwise `email_taken`: whoever registered an unverified address may not own it. Verifying it, or a password reset, proves the inbox, and then Apple connects. Each connection is audited (`account.apple_connected`); an account holds one Apple identity.
- **No password**: accounts made with Apple have none. Login then takes as long as for an unknown account and answers `invalid_credentials`. "Forgot password" adds one.
- **Account deletion**: needs the password, or, for accounts connected to Apple, a fresh sign-in by the same Apple account. The server then revokes the app's access at Apple (best effort: if Apple is unreachable the deletion still happens and only the user id is logged). Revokes sessions, anonymises the username, deletes email and password hash, purges or anonymises chat, cancels listings (escrow is destroyed), and keeps trades with the user anonymised.
- **Sanctions** (D47, `admin-cli`): a *ban* makes every session invalid at once (access tokens, refresh, WS tickets, socket heartbeats) and the CLI revokes them too; a correct password then gets `403 account_suspended` with the end date, a wrong one stays `invalid_credentials`, so a ban never reveals that an account exists. A *mute* refuses chat sends (`chat_muted`); a *market freeze* refuses listing, buying and cancelling (`market_frozen`). Sanctions are permanent or timed, lifted rather than deleted, and kept with who set them and why.
- Unverified accounts can play but can't use the market or chat until verified. While `MAILER=log`, codes appear in server logs (dev and staging only). With `MAILER=smtp` (D51) the relay connection is always TLS (implicit or required STARTTLS; plaintext only to localhost), code mails go out off the request path, and relay errors are logged by status code only, since SMTP replies can echo the address.

## 3. Input and economy integrity

- Every quantity is `Quantity(NonZeroU32)` or bounded. Gold is `Gold(i64)` and built only through checked constructors. Prices are bounded by `config.market.max_unit_price`.
- All strings have maximum lengths. Content keys are checked against the loaded content, never trusted.
- Request body limit is 16 KiB by default (larger only where justified). JSON depth is limited by serde defaults.
- Every economic change happens in one transaction with locks (see `BACKEND.md §6`) and writes `audit_log` with `request_id`. Rows are never edited, and are deleted after 12 months (D61).
- Untradable items are rejected by the market at both the API and domain layers.
- Idempotency keys stop double submits from flaky mobile networks.

## 4. Transport, deployment and secrets

- TLS ends at Caddy (prod) or the Tailscale sidecar (staging), with HSTS in prod. The API listens only on Docker networks and publishes no ports. Postgres is never published. There is no `/metrics` endpoint yet (D52); when one arrives it listens on localhost or the tailnet only.
- `X-Forwarded-For` is trusted **only** when the peer IP is in `TRUSTED_PROXIES` (Caddy). Otherwise the socket address is used.
- No CORS: the API is mobile-only for now. Add a strict allowlist when a web client arrives.
- Containers are distroless, non-root, with a read-only root filesystem, `no-new-privileges`, and memory and CPU limits.
- Secrets come from env files with mode 600 on the host, or Docker secrets, never from git or images. `.env.example` lists names only.
- CI runs gitleaks, cargo-deny (advisories, licenses, bans) and cargo-audit. Renovate keeps dependencies updated. The API image is scanned with Trivy before it is published, and the published image weekly.
- **Deploy access** (D52, INFRA §4): CI joins the tailnet only for the deploy job, as an ephemeral `tag:ci` node authenticated by GitHub OIDC (no stored Tailscale secret). The tailnet policy lets `tag:ci` reach TCP 22 on the two deploy hosts' Tailscale IPs and TCP 443 on the staging sidecar (the smoke test), nothing else (the hosts themselves stay untagged, so their existing access is unchanged; the default allow-all rule is replaced by explicit grants with policy tests). Each host has its own deploy key, pinned by `authorized_keys` to `deploy.sh` (`deploy <validated tag>`, `rollback`, `status`; no PTY or forwarding), and host keys are pinned in `known_hosts`. A leaked key or workflow can redeploy a published release, nothing more. Prod needs the owner's approval in the `production` environment.
- The `deploy` user is in the `docker` group (root-equivalent); only the forced-command key may log in as it from CI. The Dozzle agent mounts the Docker socket read-only and listens only on the VPS's tailnet address (reachable from the owner's own devices, not from CI).
- Backups are encrypted (restic) and sent to an **append-only** REST server, so the VPS can't delete them; retention runs on the home Docker LXC that hosts the REST server. Restores are tested monthly into a scratch database (`INFRA.md` §5).

**How long personal data is kept** (the privacy policy must say the same; D61). `db::housekeeping` deletes it unless noted:

| Data | Kept for |
|---|---|
| Account, game state | Until the player deletes the account (§2: anonymised, not erased) |
| Trades, sanctions | Kept, under the anonymised account |
| Sessions (user agent, keyed IP hash) | 7 days after the refresh token expires, so up to 37 days after the last refresh |
| Email codes (hashed) | 1 day after they expire |
| Chat messages and their reports | 30 days, longer while a report is open |
| Fight reports | 7 days |
| `audit_log` | 12 months |
| Container logs | Rotated by size (5 × 20 MB per container), not by age |
| Encrypted backups | 7 daily, 4 weekly, 6 monthly: up to about 7 months |
| Mails at Resend | 30 days, in the US (Resend's own policy) |

## 5. PR checklists

**Backend**
- [ ] New inputs use newtypes or validation with explicit bounds
- [ ] Economic writes: one transaction, lock or conditional update, audit row, tests for concurrency and negative or zero values
- [ ] Errors use stable codes, with no internal details in responses
- [ ] Rate-limit class chosen for any new endpoint
- [ ] No secrets, tokens, emails or passwords in logs (`tracing` fields reviewed)
- [ ] Authorization: the resource belongs to the caller (e.g. the equipment instance's `owner_id`)
- [ ] No `unwrap`/`expect` on request paths. No `unsafe`
- [ ] Migrations stay backward compatible for one release (expand, then contract later), so an automatic rollback still runs (D52)

**iOS**
- [ ] Tokens only in Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`). Cleared on logout and deletion
- [ ] No `print`. `Logger` with `privacy: .private` for user data
- [ ] HTTPS/WSS only, except the Local config. No ATS exceptions in Release
- [ ] User-generated text rendered as plain `Text` (no markdown or links from chat)
- [ ] Sensitive screens (password) use `SecureField`, and textContentType is set for password managers

**Deploy**
- [ ] New secrets go in the host `.env` (mode 600) or a GitHub environment, never in compose files, images or the repo
- [ ] Workflow actions pinned to commit SHAs; `${{ }}` values reach `run:` through `env:` only
- [ ] No published ports beyond the documented ones (Dozzle agent on the tailnet address, home stack on the tailnet/LAN)

**Content**
- [ ] `content check` passes and the balance diff has been reviewed
- [ ] New untradable or quest items are flagged correctly

## 6. Incident basics

- `admin-cli` (INFRA §8) can: show a user, revoke their sessions, ban, mute or freeze their market access (timed or permanent) and lift it, work the chat report queue (dismiss, remove the message), grant or revoke gold, items and instances, reverse a market trade, and send a test mail. Every write is audited (`audit_log.action = 'admin.<action>'`) and is a dry run unless `--yes`.
- First response to a compromised account: `sanction add <user> ban --for 1d --reason …` (revokes everything at once), then investigate `audit_log` by `user_id` and `request_id`.
- Logs keep a `request_id` on every line so actions can be traced end to end.

## 7. Review log

| Date | Scope | Findings | Status |
|---|---|---|---|
| 2026-12-08 | Phase 11: whole backend against §5 (auth and sessions, client IP and `X-Forwarded-For`, email codes, account deletion, market, gameplay pipeline, chat and realtime, assets, middleware), then `/security-review` of the Phase 11 changes (sanctions, `admin-cli`, `Action::Adjust`, trade reversal, Dockerfile, load tools) | No high or critical findings. Low: WS ticket redemption didn't check bans (a ban also revokes sessions, so narrow); load-tool cleanup deleted by username prefix, which a real player could share. Accepted: forgot-password takes longer for an existing email (registration already reveals taken emails); `audit_log` has no retention yet | Both lows fixed with tests (ban check in `ws_tickets::consume`; cleanup also needs the tools' placeholder password hash) |
| 2026-12-22 | `/security-review` of the Workshop UI (D56–D58) and Sign in with Apple (D59: identity token checks, nonce, connecting by email, accounts without a password, deletion and revocation, key handling) | No high or medium findings | — |
