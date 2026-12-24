# Roadmap

What is shipped, what v1 still needs, and what waits. One feature per branch and PR.

## Shipped

**v0.14.0** (2026-12-22) is in TestFlight with a small group of testers and talks to production. Code comments still mention the phases it was built in:

| Phases | What |
|---|---|
| 0–2 | Repository and CI, content system and validator, engine and balance simulator |
| 3–4 | Database, accounts, gameplay API |
| 5–8 | Combat; quests, achievements, leaderboard, friends; market; chat and realtime |
| 9–10 | The iOS app: every screen, live updates, accessibility |
| 11–12 | Hardening, `admin-cli`, load test, self-hosted deploy with backups |
| 13–14 | Workshop look, pixel art, sound; Sign in with Apple |

Since v0.14.0 and not released yet: the 12-month limit on the action history (D61); fixes and UI changes from testing (D63–D66).

## Next: v1

v1 means the game is complete, not only the technology. Today's items, monsters, quests and numbers are placeholders. In this order:

1. **Bugs and UI/UX** from testing v0.14.
2. **Game design**: story, characters, economy, new skills and mechanics. Decided with the owner first, then written into `GAME_DESIGN.md` and turned into `content/`.
3. **New features**, chosen from the design and the list below.
4. **App Store release**: own domain, public privacy policy (`PRIVACY_POLICY_URL`), store page.

While testers play on production, keep every change compatible with their app and their saved progress: never rename content keys, keep migrations and API changes backward compatible.

## Ideas, not planned yet

- Push notifications (craft finished, friend request), Live Activities, widgets
- Idle hunts (auto-repeat fights), dungeons and bosses, more biomes
- Friend profiles, direct messages, friend activity, gifting
- Per-category and seasonal leaderboards
- App Attest, chat word filter, admin web panel
- Uptime Kuma alerts (runbook §6), a `/metrics` endpoint
- Android or web client (web needs CORS and cookie auth)
