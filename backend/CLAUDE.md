# backend/ — Rust workspace

Read first: `../docs/BACKEND.md`, `../docs/ARCHITECTURE.md`. If the change touches auth, gold, items, the market or chat, also read `../docs/SECURITY.md`.

## Rules
- `crates/domain` is pure: no tokio, sqlx, axum, `SystemTime::now()` or `thread_rng()`. Inject `now` and seeds.
- Game numbers come from `content`, never from literals in code. Tests may use literals through fixture content.
- New feature = `crates/api/src/features/<name>/{mod,dto,handlers,service,tests}.rs`. Features never import each other.
  - Handlers only speak HTTP (extract, call the service, map the result). The service owns the logic, even when it is just one `gameplay::Caller::write` call, so features grow (validation, extra reads, Phase 5+ rules) without touching handlers, and services stay callable from tests and other entry points (WS, admin-cli).
  - `dto.rs` only when the feature has its own request or response types.
- Gameplay writes follow the pipeline in ARCHITECTURE §5: lock → settle → action → subscribers → persist + audit + outbox.
- Every new endpoint needs a utoipa annotation, an integration test, and a rate-limit class. Then regenerate `openapi/openapi.json`.
- Errors: return `ApiError` with a stable `code`. Never send `e.to_string()` to clients.
- No `unwrap`/`expect` on request paths. `#![forbid(unsafe_code)]`.
- Schema change = a new migration file. Never edit an applied one. Update BACKEND §5.

## Commands
```bash
cargo nextest run --workspace
cargo clippy --all-targets -- -D warnings
cargo sqlx prepare --workspace          # after changing queries or migrations (offline metadata in .sqlx/; CI builds with SQLX_OFFLINE=true)
cargo run -p api -- openapi > ../openapi/openapi.json
cargo deny check
cargo llvm-cov nextest -p domain --fail-under-lines 90   # coverage gate (CI)
cargo run -p admin-cli -- help          # operator CLI (INFRA §8): writes are dry runs unless --yes
docker build -f backend/Dockerfile .    # API image (from the repo root)
```
- Operator actions live in `api/src/admin/` (library only, no routes; D46). Never add an HTTP route to them, and never let a client-built `Action::Adjust` reach the engine.
- Load tests: `tools/api-load`, `tools/ws-load` against `deploy/compose.vps.yml` (INFRA §9).

## Engine
- `domain::apply(state, rules, now, action)` is the write path; `domain::catch_up` is the read path. Persist the state and the returned events.
- `domain::Rules` comes from `content::Content::rules()` (D25). Domain tests use `src/test_fixture.rs`, never real content.
