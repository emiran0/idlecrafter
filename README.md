<p align="center">
  <img src="docs/images/banner.png" alt="IdleCrafter" width="100%">
</p>

<p align="center">
  An idle crafting and combat game for iPhone, with a server that keeps playing while you're away.
</p>

<p align="center">
  <img src="docs/images/screen-home.png" alt="Home screen" width="260">
  &nbsp;&nbsp;
  <img src="docs/images/screen-mining.png" alt="Mining screen" width="260">
  &nbsp;&nbsp;
  <img src="docs/images/screen-battle.png" alt="A battle" width="260">
</p>

## The game

- **Gather** with tools that keep producing while the app is closed.
- **Craft** stations and gear, and upgrade them tier by tier.
- **Fight** monsters across biomes, cooking meals for energy.
- **Trade and chat** with other players on the market.

## Under the hood

- **iOS app**: SwiftUI, Swift 6, iOS 26, split into small Swift packages.
- **Server**: Rust (axum + PostgreSQL). It is authoritative: the app only shows what the server decides.
- **Game data**: plain TOML in [`content/`](content), validated and balance-simulated in CI.
- **Hosting**: self-hosted with Docker, deployed by tag (see [`deploy/`](deploy)).

## Run it locally

```bash
docker compose up -d          # Postgres
cargo run -p api              # API on :8080
```

Then open `ios/IdleCrafter.xcodeproj` and run the **IdleCrafter (Local)** scheme.
More in [`CLAUDE.md`](CLAUDE.md) and [`docs/`](docs).

<sub>Work in progress: not on the App Store yet.</sub>
