# itinerary

Prototype: React (frontend/) + Rust axum/sqlx (backend/) + Postgres, deployed to a DigitalOcean droplet via GHCR and Caddy. See README.md for the architecture.

- Use `mise run <task>`; tool versions are pinned in mise.toml.
- API routes live under `/api`. The frontend calls relative `/api/...` URLs, never an absolute host. The one exception is `mobile/src/platform.ts`, which the app build swaps in for `frontend/src/platform.ts`.
- mobile/ holds the iOS and Android apps. They run the same frontend; put app-only behavior in mobile/src, not in frontend/.
- Schema changes are new files in backend/migrations/; never edit an applied migration.
- Use sqlx's runtime query functions (`sqlx::query`, `query_as`), not the compile-time `query!` macros, so builds don't need a database.
- Before committing, run `mise run check`.
- Deploy = push to main. Production config is deploy/compose.prod.yaml.
