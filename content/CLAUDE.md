# content/ — game data

Read first: `../docs/CONTENT.md` (schemas, conventions, validation) and `../docs/GAME_DESIGN.md` (what the numbers mean).

## Rules
- Never rename or delete a shipped key. Set `deprecated = true` and add a new key instead.
- Quest materials are `untradable = true` and have `gold_value = 0`.
- Meals must have a `restore_energy` effect (energy only comes back from meals, D18).
- Achievements always have a `category` and give XP only.
- Comment *why* a balance number was chosen or changed.
- Icons: `assets/icons/<key>.png`, 32×32 pixel art. Run `tools/gen-icons` for missing placeholders. It never overwrites existing files.
- Schema change (new field or kind) = update the Rust structs in `backend/crates/content`, the validator, and `docs/CONTENT.md` in the same PR.

## Commands
```bash
cargo run -p content -- check
cargo run -p content -- simulate --days 30
cargo run -p content -- changelog <old_tag> <new_tag>
cargo run -p gen-icons
```
