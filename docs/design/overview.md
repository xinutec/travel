# travel — architecture & scope

Travel on the Xinutec fleet. The first thing it owns is every reservation in
one place: trains, flights, hotels, events, appointments. Other travel concerns
(journeys, live status, trip notes) join as they come. It replaces the booking apps' read side (what is booked,
the ticket, live status, reminders) so most of them can be uninstalled. It does
not replace their write side: buying, checking in and calling a car stay with
the provider.

Built the way `life` is built (`~/Code/life/docs/design/overview.md`); where this
file is silent, life's choice holds.

---

## 1. Shape

Rust + axum, Angular (Material 3, zoneless), MariaDB via `sqlx`, one image
`xinutec/travel:latest`, isis k3s, namespace `travel`, nightly dump into the
restic backup. Android is the shared `org.xinutec:shell` WebView wrapper. Login is
Nextcloud identity, as in every fleet app.

The server holds the truth, so a ticket is reachable from any browser and the
phone is one client among several.

## 2. Ingest — Gmail API, read-only

The server reads Gmail itself, with the `gmail.readonly` scope.

- **Read-only on purpose.** The fleet's threat is destruction. A leaked token
  with this scope can read mail but cannot delete or send it. An IMAP app
  password could do both, so it is not used.
- **OAuth as health does it.** An OAuth client in the existing Google Cloud
  project, **published to Production**. In Testing, Google expires refresh tokens
  after 7 days. That is what stopped health's weight sync in July 2026. The
  refresh token lives in a k8s secret, `travel/travel-google`. Re-consent
  uses a loopback redirect on the Mac. `gmail.readonly` is a restricted scope, so
  the consent screen will warn "unverified app"; for one user this is accepted.
  *Expected to work as health's scopes did; confirm at setup.*
- **Incremental.** One full search on first link, then `users.history.list` from
  the stored `historyId` on a timer. Polling, not Pub/Sub push: push needs a GCP
  topic and a public webhook for a gain of minutes.
- **What is read.** A Gmail query of known provider senders, plus any message
  with a `.pkpass` attachment. A new provider is one line in that list.
- **Idempotent.** Keyed on the Gmail message id. Re-reading a message is a no-op;
  a provider's update email (seat change, exchange) merges into the same
  reservation (§4).

## 3. Extraction — KDE's kitinerary

`kitinerary-extractor` (nixpkgs `kdePackages.kitinerary`, 26.08.3, Linux only)
turns an email, PDF, pkpass or ticket barcode into schema.org JSON-LD
(`TrainReservation`, `FlightReservation`, `LodgingReservation`,
`EventReservation`, …). It runs on the server, beside the backend.

- **Why not our own parsers.** It carries 234 provider scripts and the barcode
  standards that make a ticket readable without its provider: IATA boarding
  passes, UIC 918.3, ERA FCB/DOSIPAS, VDV, Apple Wallet. Writing that is years of
  someone else's work.
- **How it is called.** As a process per document, with JSON on stdout. The
  binary is installed to libexec, not bin; the image build must find it there.
- **An email it cannot read is not dropped.** It lands on an "unread bookings"
  screen with a link to the message. A silent miss is the failure this app exists
  to prevent.

### Provider coverage, checked against kitinerary 26.08.3's scripts

| Has a provider script | No script |
|---|---|
| Deutsche Bahn, SNCF, Eurostar, Trainline, ÖBB, SBB, NS | TrainPal, Greater Anglia |
| Ryanair, easyJet, SWISS, British Airways, Lufthansa, United, Air Canada | Air Transat |
| Booking.com, Eventbrite | Marriott, Fresha |

"No script" is not "unsupported": the generic paths still apply. Those are
schema.org markup in the email, the boarding-pass and rail barcode decoders, and
Wallet passes. "Has a script" is not "works on today's emails" either. Both get
settled against real messages (§8).

## 4. Data model

- **`reservation`** — one leg or stay: `ulid`, `kind`, `provider`, `booking_ref`,
  `status`, start and end, from and to place, seat or room, the full extracted
  JSON-LD, `deleted_at`. Nothing hard-deletes.
- **Times are UTC plus the place's IANA zone.** A London→Paris leg departs in
  London time and arrives in Paris time, and the screen shows each in its own
  zone.
- **`document`** — what gets shown at a gate: PDF, pkpass, barcode payload and
  format. The original bytes are kept. The barcode is re-rendered from the
  payload rather than from a photo, so it scans.
- **`trip`** — reservations grouped by time and place, derived, with a manual
  override.
- **`source_message`** — the Gmail id and which reservations it produced, so any
  row can be traced to its email.
- **Merging.** Two messages about one booking (confirmation, then exchange)
  merge on provider + booking ref + leg. kitinerary's merge rules decide what
  counts as the same leg.

## 5. Offline

Reservations and documents sync to the phone with life's local-first pattern
(`~/Code/life/docs/design/sync.md`). The ticket must open with no signal: a
station barrier, a plane, a border. The server is the only writer for
extracted fields, so conflicts reduce to user notes and overrides.

## 6. Out to the user

- **Calendar.** Each leg is written to Nextcloud over CalDAV with ref and seat.
  These events are ours, so they can be corrected; events Gmail makes cannot be
  edited through the API.
- **Live status** (phase 2). Near departure the server polls operator data:
  TfL, SNCF and NS have official APIs; DB, ÖBB and SBB have public
  journey-planner interfaces. Flights need a flight-status API; that one is open
  (§9).
- **Push** (phase 2). From the server, so it does not depend on 30 apps'
  notifications. The channel is open (§9).
- **Actions.** Deep links into the provider: check-in pages, a ride app with the
  destination filled in. They are launched, not replaced.

## 7. Non-goals

Buying tickets. Booking rides: no public API. NFC transit tickets (Navigo, IDF
Mobilités): they live on the phone's secure element, and only the operator's
app can load them. Loyalty balances.

## 8. First slice

Link Gmail → extract → a read-only wallet and itinerary showing the
Eurostar/TGV/ICE trip of 3–6 Dec 2026, with its barcodes.

**Real emails never enter this repository.** It will be public like the rest of
the fleet's apps, and a booking ref plus a surname is enough to manage a
booking. Tests use kitinerary's own test vectors or synthetic messages;
checks against real mail run against the live mailbox and commit nothing.

## 9. Open decisions

- **Push channel:** self-hosted ntfy, or UnifiedPush through it. No push
  infrastructure exists on the fleet yet.
- **Flight status:** which API, and whether a paid tier is worth it.
- **Google client:** a new OAuth client in the same Cloud project as health's,
  or a separate project.
- **CalDAV code:** life has it (`src/calendar/`). Copy, or extract to a shared
  crate first. Copying adds one more copy to the duplication the apps
  unification is trying to remove.
- **Where kitinerary runs:** in the app image (Debian base, would need a
  nix-built binary copied in) or a sidecar container.
