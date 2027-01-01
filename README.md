# travel

Travel on the Xinutec fleet. First, every reservation in one place: trains,
flights, hotels, events, appointments.
Reads them from Gmail, extracts them with KDE's kitinerary, keeps the tickets
offline on the phone, and says when to leave and how, live; on working days, the
commute between home and work too.

Design: [`docs/design/overview.md`](docs/design/overview.md), its screens
[`docs/design/screens.md`](docs/design/screens.md). What comes next, and the
goal: [`docs/roadmap.md`](docs/roadmap.md).

## Link Gmail

`scripts/google-auth.py CLIENT_JSON OUT` runs Google's loopback consent for
`gmail.readonly` and writes the refresh token to `OUT` (mode 600). The OAuth
client is "Xinutec Travel" in the same Google Cloud project as health's, which
is published to Production so the token does not expire after 7 days. Neither
the client secret nor the token goes in this repository.

## Messages

Trouble on the commute, "time to leave", delays (and the change of trains one
breaks), cancellations and platform changes go to the owner through ntfy
(`NTFY_URL`, `NTFY_TOKEN`; `NTFY_PUBLIC_URL` gives Settings its link). They are
found on the server (the leave time from where the owner is, by OwnTracks), so
ntfy carries them; offline, the app still shows the last plan it had.

On an Android phone they come in the ntfy app, which Settings' link opens
(`ntfy://`). The web app installed beside it gets its own copy of each.

In a browser, ntfy's web app needs three things once: sign in before opening the
topic (after signing in it shows its start page, not the topic), allow
notifications, and turn on Background notifications in its settings, or
messages stop when the tab closes.

## Commute

Set Home and Work in Settings. On working days the server plans the way between
them by TfL's open API (`TFL_BASE_URL`, no key) and follows the owner from
the door to the train, reading where they are and what they are doing from
health (`HEALTH_URL`, `HEALTH_TOKEN`: health's `INTERNAL_TOKEN_TRAVEL`).
Without health it knows neither where the owner is nor how long their walk
takes, and plans nothing.

## Develop

Built like music and life: Rust (axum) + Angular 22 + MariaDB, one image
`xinutec/travel:latest`.

```sh
nix develop
./scripts/dev-db.sh             # MariaDB on 127.0.0.1:3307
cp .env.example .env            # then fill it in
cargo run
cd frontend && pnpm install && pnpm start
```

kitinerary-extractor is Linux only, so on a Mac nothing is extracted; the DB
tests use `tests/fixtures/stub-extractor.sh` in its place.

`scripts/setup-hooks.sh` activates the commit gate (`gate.dhall`).
