# itinerary

A collaborative itinerary planner to share with family and friends.

**Live:** https://itinerary.scottlapaglia.com · **Source:** https://github.com/lil-scrub/itinerary

## Architecture

```
frontend/   React + TypeScript (Vite). Calls the API at /api/*.
mobile/     iOS and Android apps (Capacitor) that run the same frontend.
backend/    Rust (axum + sqlx). Serves /api/* and, in production, the built frontend.
            migrations/ holds SQL migrations, which run automatically on startup.
compose.yaml            Local Postgres for development.
Dockerfile              Single production image: builds the frontend, then the Rust server.
deploy/                 Production compose stack and droplet-side deploy script.
.github/workflows/      CI: build image → push to GHCR → deploy to the droplet.
mise.toml               Tool versions (Node, Rust) and project tasks.
```

```
Browser ──https──▶ Caddy (droplet, auto-TLS) ──▶ app container :8080 ──▶ Postgres container
                                                   ├─ /api/*  → axum handlers
                                                   └─ /*      → static React build
```

In development, Vite (`:5173`) serves the frontend and proxies `/api` to the Rust server on `:3000`.

## Getting started

Requires [mise](https://mise.jdx.dev) and Docker.

```sh
mise install        # Node + Rust at the pinned versions
mise run install    # npm deps + crates
mise run dev        # Postgres, API on :3000, web on http://localhost:5173
```

Locally, a bar at the bottom of the page switches between accounts without a password. Production builds leave it out, along with the API behind it.

## Tasks

| Task | What it does |
| --- | --- |
| `mise run dev` | Start Postgres, the API and the web dev server |
| `mise run check` | clippy, rustfmt and TypeScript checks |
| `mise run test` | Backend tests against the local Postgres |
| `mise run db:seed` | Add demo accounts and trips locally, or reset them. Start `dev` once first |
| `mise run db:reset` | Wipe and restart the local database |
| `mise run build` | Build the production Docker image locally |
| `mise run deploy` | Push `main` and watch the deploy workflow |
| `mise run logs` | Tail production logs on the droplet |

## Database

Postgres 17. Add a migration as `backend/migrations/NNNN_description.sql`; it runs on the next server start, locally and in production. Local connection: `postgres://app:app@localhost:5602/app`.

## Google sign-in

Off until `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` are set: in `.env` at the repo root for local development (gitignored), and in `~/apps/itinerary/.env` on the droplet for production. Create a "Web application" OAuth client in the [Google Cloud console](https://console.cloud.google.com/auth/clients) with these redirect URIs:

- `https://itinerary.scottlapaglia.com/api/auth/google/callback`
- `http://localhost:5173/api/auth/google/callback`

## Google Maps import

"Add a stop" can import a place from a Google Maps link. That works without a key, but many links have no address. To show addresses for those, set `GOOGLE_MAPS_API_KEY` in the same two `.env` files as above. In the Google Cloud console, turn on billing and "Places API (New)", restrict the key to that API, and set a daily quota as a backstop.

Lookups go through a queue, four at a time, and stop at 300 billable requests a day (`DAILY_LIMIT` in `backend/src/maps/google.rs`), which stays under the 10,000 a month Google gives free. After that, stops show no Google address until midnight UTC. The `google_usage` table has the daily counts.

Google's terms allow storing a place's ID but not its address. So stops keep only the ID, and the address is fetched when a trip is opened and shown with a "Google Maps" credit. The terms also require the site to have a public privacy policy and terms of use that refer to Google's.

## Map services

Addresses, travel times and map links all go through the `Maps` trait in `backend/src/maps/mod.rs`, so the app never calls Google directly. `maps/google.rs` is the Google version. Without a key the app uses `NoMaps`, which looks nothing up. To switch to another service, implement `Maps` in a new file next to `google.rs` and choose it in `maps::from_env`. The frontend shows whatever links and credit the service returns.

Place IDs only work with the service that issued them, so each stop records which one that was (`stops.place_provider`). After a switch, IDs from the old service are hidden and nothing is sent to the new one. They come back if you switch back, unless someone edits the stop in the meantime. Importing still reads Google Maps links, since that's what people paste. Only the lookup for a link's place goes through the trait.

## Travel times

Each trip shows how long it takes to get from one stop to the next. Under 15 minutes on foot it shows the walk. Otherwise it shows the drive, plus public transport for people who turn that on in their account settings. These come from Google's Routes API with the same `GOOGLE_MAPS_API_KEY`. In the Google Cloud console, turn on "Routes API" and add it to the key's API restrictions. Without a key, no travel times are shown.

Google's terms don't allow storing route times, so the browser looks up each leg when it scrolls into view and keeps it until the page closes. Routes has its own cap of 300 billable requests a day (the same `DAILY_LIMIT`), counted in the `routes` column of `google_usage`. A leg costs one request if it's walkable and two or three if not. Public transport times are for leaving now, because stop times don't carry a time zone.

## Exchange rates

"Edit trip" can turn on an exchange rate, shown at the top of the trip. Each person sees it in the currency of the home country in their account settings. People who haven't set one see the trip's own home currency. Rates come from [Frankfurter](https://frankfurter.dev), which is free and needs no key. The server keeps each rate in memory for an hour. They are daily reference rates, so banks and card companies will charge a little more. `frontend/src/currencies.ts` lists the currencies people can pick, and `backend/src/account.rs` has each country's currency.

## Mobile apps

`mobile/` wraps the frontend in native iOS and Android apps with [Capacitor](https://capacitorjs.com). There's no second copy of the UI: `mobile/vite.config.ts` builds `frontend/src`, swapping in `mobile/src/platform.ts` wherever the frontend imports its `platform.ts`. That file holds everything that differs in the apps:

- **API calls** go to the live site by full URL, since the app's pages load from the phone (`capacitor://localhost` on iOS, `https://localhost` on Android). The server allows those two origins through CORS, without credentials.
- **Sessions** are bearer tokens, not cookies. Requests with `X-Client: app` get the token in the sign-in response's body, and the app keeps it in Preferences. Browsers never get one, so page scripts can't read a session.
- **Google sign-in** happens through the phone, since Google blocks its sign-in page inside apps. The app sends the resulting ID token to `POST /api/auth/native/google`, which checks it against Google's published keys (`backend/src/native.rs`). Tokens are issued for the website's OAuth client, so `GOOGLE_CLIENT_ID` covers both.
- **Sign in with Apple** is on iOS only. The App Store requires it alongside Google, and Google Play doesn't. `POST /api/auth/native/apple` checks Apple's token for the bundle ID in `APPLE_APP_ID`. Like Google, a verified email signs in to the existing account with that email.
- **Account deletion** is on the account page, for everyone, because both stores require it. It deletes the trips the person owns, for everyone on them.

`mobile/src/native.ts` opens other sites in an in-app browser and handles Android's back gesture. `mobile/src/native.css` keeps the page clear of the status bar and home indicator.

```sh
mise run mobile:sync      # build, then copy into mobile/ios and mobile/android
mise run mobile:android   # open in Android Studio
```

Opening the iOS project (`npx cap open ios` in `mobile/`) needs a Mac with Xcode. The `mobile` workflow builds both apps unsigned on every push that touches `frontend/` or `mobile/`, and the Android run saves a debug APK you can install on a phone.

### Before the first store release

- **Google, iOS:** create an "iOS" OAuth client for bundle ID `com.scottlapaglia.itinerary`, put its ID in `GOOGLE_IOS_CLIENT_ID` in `mobile/src/config.ts`, and add its reversed form (`com.googleusercontent.apps.…`) as a URL scheme in `mobile/ios/App/App/Info.plist`. Until then the iOS app hides the Google button.
- **Google, Android:** create an "Android" OAuth client for package `com.scottlapaglia.itinerary` with the SHA-1 of each signing key: the debug key, your upload key, and Google Play's app signing key.
- **Apple:** turn on the Sign in with Apple capability for the App ID in the developer portal. `mobile/ios/App/App/App.entitlements` already asks for it.
- **Privacy policy:** both stores ask for its URL. The policy at scottlapaglia.com/privacy.html covers Meal Prepper only, so it needs a section on Itinerary.
- Bump `versionCode`/`versionName` in `mobile/android/app/build.gradle` and the version in Xcode for each release.

## Deployment

Every push to `main` builds `ghcr.io/lil-scrub/itinerary` and deploys it to the DigitalOcean droplet, where it lives in `~/apps/itinerary`. Caddy routes `itinerary.scottlapaglia.com` to the app and handles HTTPS. The production database password is generated on first deploy and stored in `~/apps/itinerary/.env` on the droplet.

Repository secrets used by CI: `DROPLET_HOST`, `DROPLET_USER`, `DROPLET_SSH_KEY`.

## Monitoring

Grafana is at https://grafana.scottlapaglia.com (user `admin`; the password is in `~/monitoring/.env` on the droplet). The "Itinerary" dashboard shows requests, latency and errors per route, Google lookups against the daily cap (`google_routes_requests_today` and `google_routes_requests_total` are exported for travel times too), exchange rate lookups, Postgres and the app's containers. "Droplet" shows the host and every container.

The server serves Prometheus metrics on `METRICS_ADDR` (`:9464` in production), a separate port that Caddy doesn't route, so only Prometheus on the `monitoring` network can reach it. Locally it's off. `itinerary-db-exporter` in `deploy/compose.prod.yaml` covers Postgres. The Prometheus and Grafana stack is shared by every app on the droplet and lives in `~/monitoring` there.

## Backups

`itinerary-backup.timer` on the droplet dumps the database to `/var/backups/itinerary` at 18:00 UTC every night and keeps 30 days. The dumps stay on the droplet, so they cover mistakes and bad deploys but not losing the droplet itself.

The files are in `deploy/backup/`. Deploys don't install them. After changing them, copy `backup.sh` to `/usr/local/sbin/itinerary-backup` and the two units to `/etc/systemd/system/`, then run `systemctl daemon-reload`.

On the droplet:

```sh
systemctl start itinerary-backup          # back up now
journalctl -u itinerary-backup -n 20      # see recent results
```

To restore, which replaces everything in the live database:

```sh
cd ~/apps/itinerary
docker compose stop itinerary
docker compose exec -T db pg_restore -U app -d app --clean --if-exists --single-transaction < /var/backups/itinerary/<file>.dump
docker compose start itinerary
```
