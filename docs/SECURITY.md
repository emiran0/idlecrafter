# Security

Read this before touching auth, anything economic (gold, items, market), chat, or deployment. The checklists in §5 apply to **every PR**.

## 1. Threat model (short)

| Asset | Threats | Main mitigations |
|---|---|---|
| Accounts | Credential stuffing, brute force, session theft, enumeration | Argon2id, rate limits per IP + identifier, generic errors, opaque revocable sessions, refresh rotation with reuse detection, Keychain on device |
| Economy (gold, items, instances) | Negative or overflowing values, race conditions, replay, market abuse | Newtypes, checked math, DB `CHECK`s, row locks + conditional updates, idempotency keys, audit log, admin reversal |
| Game fairness | Client-side cheating, scripted clients | Server-authoritative engine, deterministic seeds held on the server. App Attest is v2 |
| Chat / social | Spam, abuse, harassment, injection | 300-char limit, control characters stripped, rate limits, verified email to send or report, personal mute (server-side, all devices), reports, global sanctions via CLI (Phase 11), plain-text rendering only |
| Realtime | Token leaks in URLs, socket floods, slow-reader stalls | Single-use 30 s tickets (the access token never goes in a URL), sessions re-checked every heartbeat, per-user and per-instance socket caps, 4 KiB / 30-per-10 s inbound limits, bounded per-socket queues that kick slow readers |
| Infrastructure | Exposed DB, leaked secrets, vulnerable dependencies | DB only on internal networks, secrets in env or files outside git, distroless non-root images, cargo-deny + audit, gitleaks |
| Personal data | Email leaks, log leaks | Emails never in logs, hashed IPs, account deletion, data minimisation |

## 2. Authentication and sessions

- **Register**: username `^[a-z0-9_]{3,20}$` (case-insensitive unique, no `@`), valid email, password 10–128 chars checked against a small common-password list. Usernames on a reserved list (`admin`, `system`, …) are rejected.
- **Login**: `identifier` + `password`. If the identifier contains `@` it's treated as an email, otherwise as a username. The error is always `invalid_credentials`. The server runs a dummy Argon2 verify when the user doesn't exist, so timing doesn't reveal accounts.
- **Throttling** (D32, values in `api::core::config::Limits`): unauthenticated auth endpoints 10/min per IP; login 5/min per identifier, and after 10 failures from one IP each further failure locks that identifier for that IP for 2 s, 4 s, 8 s … up to 15 min (forgotten after a quiet day); 200 created accounts/hour server-wide (failed attempts don't count); refresh 30/min per IP; authenticated endpoints 120/min per user; dev-only `/assets` 600/min per IP; WebSocket upgrades 60/min per IP; chat 5 messages per 10 s per user (plus at most 30 socket frames per 10 s). Password checks on `/me/password` and `DELETE /me` use the same backoff per user. Argon2 runs at most 4 at a time. Limited requests get `429 rate_limited` with `Retry-After`.
- **Tokens**: 32 bytes from the OS random generator, base64url. Only SHA-256 hashes are stored. Access token lasts about 1 h, refresh token 30 days.
- **Refresh rotation**: each refresh issues a new pair and marks the old refresh token rotated. If a rotated token is presented again, the whole family is revoked (theft detection).
- **Logout** revokes the session. **Logout-all**, **password change** and **password reset** revoke every session (password change then returns a fresh pair, D34).
- **Email codes** (verification, reset): 6 digits, hashed with their row id, expire after 15 min, at most 5 attempts, single use, and only the newest code of a purpose works. Sends: 1 per minute and 5 per hour per purpose. Every failure is the same `invalid_code`. Reset responses never say whether the email exists (a throttled forgot-password is silently dropped). A successful reset also marks the email verified.
- **Account deletion**: needs the password. Revokes sessions, anonymises the username, deletes email and password hash, purges or anonymises chat, cancels listings (escrow is destroyed), and keeps trades with the user anonymised.
- Unverified accounts can play but can't use the market or chat until verified. While `MAILER=log`, codes appear in server logs (dev and staging only).

## 3. Input and economy integrity

- Every quantity is `Quantity(NonZeroU32)` or bounded. Gold is `Gold(i64)` and built only through checked constructors. Prices are bounded by `config.market.max_unit_price`.
- All strings have maximum lengths. Content keys are checked against the loaded content, never trusted.
- Request body limit is 16 KiB by default (larger only where justified). JSON depth is limited by serde defaults.
- Every economic change happens in one transaction with locks (see `BACKEND.md §6`) and writes `audit_log` with `request_id`.
- Untradable items are rejected by the market at both the API and domain layers.
- Idempotency keys stop double submits from flaky mobile networks.

## 4. Transport, deployment and secrets

- TLS ends at Caddy, with HSTS. The API listens only on the Docker network. Postgres is never published to the host's public interfaces. `/metrics` listens on localhost or the tailnet only.
- `X-Forwarded-For` is trusted **only** when the peer IP is in `TRUSTED_PROXIES` (Caddy). Otherwise the socket address is used.
- No CORS: the API is mobile-only for now. Add a strict allowlist when a web client arrives.
- Containers are distroless, non-root, with a read-only root filesystem, `no-new-privileges`, and memory and CPU limits.
- Secrets come from env files with mode 600 on the host, or Docker secrets, never from git or images. `.env.example` lists names only.
- CI runs gitleaks, cargo-deny (advisories, licenses, bans) and cargo-audit. Renovate keeps dependencies updated. Images are scanned (e.g. Trivy) before deploy.
- Backups are encrypted (restic) and restores are tested monthly (`INFRA.md`).

## 5. PR checklists

**Backend**
- [ ] New inputs use newtypes or validation with explicit bounds
- [ ] Economic writes: one transaction, lock or conditional update, audit row, tests for concurrency and negative or zero values
- [ ] Errors use stable codes, with no internal details in responses
- [ ] Rate-limit class chosen for any new endpoint
- [ ] No secrets, tokens, emails or passwords in logs (`tracing` fields reviewed)
- [ ] Authorization: the resource belongs to the caller (e.g. the equipment instance's `owner_id`)
- [ ] No `unwrap`/`expect` on request paths. No `unsafe`

**iOS**
- [ ] Tokens only in Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`). Cleared on logout and deletion
- [ ] No `print`. `Logger` with `privacy: .private` for user data
- [ ] HTTPS/WSS only, except the Local config. No ATS exceptions in Release
- [ ] User-generated text rendered as plain `Text` (no markdown or links from chat)
- [ ] Sensitive screens (password) use `SecureField`, and textContentType is set for password managers

**Content**
- [ ] `content check` passes and the balance diff has been reviewed
- [ ] New untradable or quest items are flagged correctly

## 6. Incident basics

- `admin-cli` can: revoke a user's sessions, ban or mute globally, freeze market activity for a user, reverse a trade (from the audit log), grant or revoke items and gold (audited).
- Logs keep a `request_id` on every line so actions can be traced end to end.
