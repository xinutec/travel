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
- **Incremental, by search.** Every 15 minutes the configured search runs with
  `after:` a day behind the newest message a completed run stored; the first
  run reaches `GMAIL_BACKFILL_DAYS` back (365). Already-stored ids are skipped.
  Not `users.history.list`: it lists every change in the mailbox and would need
  the sender filter re-applied by hand. Not Pub/Sub push: a GCP topic and a
  public webhook for a gain of minutes.
- **One owner.** `GMAIL_OWNER` names the Nextcloud user the linked Gmail
  belongs to; any other signed-in user sees an empty app. Linking from inside
  the app (a Web OAuth client, one link per user) comes when a second person
  wants it.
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
- **How it is called.** As a process per message, raw RFC 822 on stdin, JSON on
  stdout (`src/extract.rs`). The image installs Debian trixie's
  `libkitinerary-bin` (24.12) at
  `/usr/lib/x86_64-linux-gnu/libexec/kf6/kitinerary-extractor`; nixpkgs has
  26.08. If 24.12 misses what 26.08 reads, forky's 26.08 is the next step.
- **What it reads is tickets, not confirmations.** Measured 2026-12-02 over 70
  days of real train mail with 26.08: Trainline's email gave all three legs
  (from its attached PDF tickets and calendar file); none of Eurostar's or
  SNCF's emails gave anything. kitinerary's Eurostar script matches only ticket
  barcodes, PDFs and Wallet passes, and Eurostar's emails carry none: the ticket
  is in its dashboard after API. Its SNCF email reader matches the sender and
  found nothing, so that format has moved on. A provider whose email carries no
  ticket needs either the ticket file (§6, "Actions") or a parser of our own
  for its confirmation.
- **Our own readers, where kitinerary reads nothing.** `src/eurostar.rs` reads
  Eurostar's booking and exchange confirmations: reference, class, date,
  stations, times and seat, in the order the email always gives them. A value
  that does not read gives nothing, and the message stays under "Not
  understood". A time gets a zone only from a station it knows. Others read
  Trainline's delays, SNCF's bookings, Booking.com's stays, and SWISS's flights
  (`src/swiss.rs`): its confirmation carries a calendar file for each, with the
  times a boarding pass lacks, and long before one is issued. The stored
  version is kitinerary's plus each reader's, so a change to either re-reads
  every message.
- **A newer statement replaces an older one.** A Eurostar confirmation states
  the whole booking as it stands, so legs read from it drop what older messages
  said about the same reference: an exchanged trip is no trip.
- **When to be at the station.** Eurostar's "Essential info" email gives the
  exact time it asks you to arrive for that trip, at that station; it is read
  as advice and folded into its leg (matched by reference, day and departure
  station, so a day trip's two legs each get their own), the newer of two
  winning. Without one, the server's rules apply (`src/be_there.rs`): per
  operator, departure zone, fare and how far a flight goes, each with its
  source. Between two flights the gate counts, not the hours an airport asks
  of those who come from the town. Each leg carries
  the result, so the screen and the leave-time planner agree; the booking's
  details say which it used.
- **When to leave.** The owner's newest OwnTracks position is read from
  health each minute, at the start of the loop's tick (`src/health.rs`, over
  health's `/internal/v1`, whose types travel pins as `health-api`; only the
  newest and the good one before it are kept, `src/position.rs`). From the
  day before, hourly, and every ten minutes in the last
  three hours, a journey's first train (and a connection, once the train
  before it has arrived) is planned from there with Transitous
  (`src/leave.rs`), aiming ten minutes before a train nobody advised on; of
  two ways that set off within five minutes, the one with fewer changes. The
  screen says when to set off by public transport and by car, and ntfy says
  "time to leave" once, two minutes before. Once the owner is
  at the station, any plan still shown is cleared; a plan that moves the
  leave time later than told sends a "no rush" correction, and "time to
  leave" comes again at the new time. A station a ticket does not place is
  looked up once by name and remembered (`src/station_geo.rs`).
- **Where you are is the server's call.** "At the station" is a fresh
  OwnTracks position within 300 m of the boarding station in the three hours
  before the train leaves (`leave::here`; passing through it on the way to work
  is not being there for it), sent with each leg with the fix's time. The screen
  follows it online; the device's own location stands in only offline, when
  the itinerary is a kept copy (a Mac at home is never where you are).
- **A change of trains.** A ride leads to the next one booked to leave once it
  is in, within six hours (`src/change.rs`). The server says the minutes to
  spare between them, as the trains run; below zero, the change is too short. At
  one station they are from the arrival to when to be there, or to the
  departure where nobody advises. To another station they are from door to door:
  five minutes off the train, the way there, and ten to the next train. Missed
  is another matter: the owner there after its gates close, or it leaves. A way
  nobody knows gives no answer. A delay that breaks a change is told
  ([status](status.md)).
- **The way between stations.** Up to 25 minutes it is on foot (Paris Est →
  Gare du Nord), walked once with Transitous and kept per pair of stations
  (`src/walks.rs`): minutes, metres, the named streets, stairs, and the line
  thinned to 80 points. The next train carries it, so it is kept offline, and
  the screen shows it between trains with a small sketch (no map tiles).
  Farther (Gare de Lyon → Gare du Nord), it is the last ride that is there in
  time, planned as the way from home is (`src/leave.rs`) but from the station
  the train before comes in at: from the booking on, once a day, as a city's
  timetable reaches about four weeks ahead; and once that train is in, from
  where the owner is.
- **The owner's places.** Home and work are set in Settings, never inferred:
  an address searched (Transitous's geocoder, ranked near the phone), or the
  phone's own position pinned, and named as the owner likes (`src/saved.rs`).
  Health infers both too, but an office move counts here the day it is set.
- **The way home.** After a journey's last train the
  way home is planned (`src/homeward.rs`): on board from the arrival station,
  then every ten minutes from where the owner is, until home or three hours
  after arriving; the soonest way, fewer changes winning a close race, and by
  car.
- **The commute.** On working days (Monday to Friday but for England's bank
  holidays, by rule: `src/commute/workday.rs`), London time, the loop plans the
  way to work from 05:00 to 15:00 while a fresh position puts the owner within
  100 m of home, and the way home from 14:00 to midnight while it puts them
  within 100 m of work (`src/commute/`, TfL's open API in `src/tfl.rs`).
  Each way has its own station, the first ride of TfL's way from where it
  starts, found once a day, and its own walk: health's journeys that way
  (`walking`, by its p80, four walks in five), asked every six hours,
  TfL's estimate until health has one. From the moment the owner would be
  on the platform, leaving no sooner than five minutes from now (the lift, a
  coat: health's walk starts at the door), TfL plans the fastest ways on;
  each catches the live train on its line and direction nearest its
  timetabled one, and arrives later or sooner by the same difference. A
  train with no direction on the board takes its platform side's ("Southbound"),
  and one the board says ends short of where the ride is left (by the line's
  stop order, read once a day) is not that route's. The soonest three are
  offered, none that leaves earlier than another only to arrive later. Only
  TfL's planner is needed for a plan: without its live board the timetable
  stands, marked so, and without its line status that is said to be unknown.
  When nothing runs, the planner answers with the next day's trains; one more
  than two hours off is not offered.
- **Trouble on the way.** A line's trouble matters where the owner rides it:
  the planner marks the rides it touches, and the line they usually begin on
  (health's journeys) counts when no way offered takes it. A serious one there,
  no train at all, or a way 20 minutes longer than usual is told through ntfy
  with what to do (`src/commute/warn.rs`): once it has stood three minutes, to
  work from 07:30 until aboard, home once they have left. Another message comes
  only when what to do changes, and one when it has been clear for ten minutes.
- **Following it.** Leaving starts the commute, once a fix or health shows it:
  a silent phone has not left (at night it reports once an hour). The loop
  follows it while it keeps planning: on the way (the rest of the walk by the
  distance left), at the station (within 300 m; on the platform two minutes
  after reaching it, and from then on the train pulling in is still one to
  catch), and aboard. Aboard is being farther from the last good fix than a
  walk could take them, in whatever direction and on whichever train, or
  health's account of now (`/internal/v1/now`, when no more than five minutes
  behind), which also sees the walk begin before a radius does. The board drops
  a train as it leaves, so the screen then says when the ride ends by when it
  began and how long the plan's first train takes, until the owner is seen at
  the end or a quarter of an hour after. It ends there, after two hours, or
  when the loop has not planned it for fifteen minutes. A phone without signal
  (a station, a tunnel) uploads its fixes late, in a batch, and guesses from
  masts meanwhile: a fix vaguer than 250 m is no news, and the loop catches up
  when good ones arrive.
- **The commute's rules are measured, not guessed.** Each distance and speed
  in `src/commute/following.rs` and `src/position.rs` was scored by replaying
  the owner's recorded commutes through the rules, minute by minute, with only
  what had reached the server by then, and against whole days without one
  for false claims. A rule that reads well can still never fire: each minute
  plans anew, so the train planned is always minutes away.
- **One pass a minute.** The loop builds the itinerary once per tick and
  hands it to every step (live status, leave plan, walks, the way home,
  messages), so they read the same legs: how the trains run as just looked up,
  and what a step plans, next tick. Rules live on the server, which sends answers the screen only compares
  (`here_until`, the way home's `until`, the gates). Plans untouched for 30
  days are dropped (`src/prune.rs`); walks and station places stay, keyed by
  name and country.
- **History.** The cards' tables keep only the latest of each thing. `history`
  (`src/history.rs`) keeps every one: each look-up of a train, each plan to
  leave or go home, each alert sent, and each minute of a commute with where
  the owner was seen, what health said, and the plan, its end or why it
  failed. It answers why an alert came when it did, and is what the commute's
  rules can be measured against. It holds distances, never a position: health
  has the fixes. Kept for 90 days.
- **Station codes.** kitinerary places a Benerail code (Eurostar's tickets use
  them) but keeps the code as its name. `src/data/benerail.tsv` maps codes to
  names, from Wikidata P8448, regenerated by `scripts/gen-stations.py`.
- **An email it cannot read is not dropped.** It lands under "Not understood",
  in Settings, with a link to the message, and one whose reading failed lately is
  said on the home screen. A silent miss is the failure this app exists to
  prevent.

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

**As built (first slice):** `source_message` holds each message verbatim with
kitinerary's JSON beside it and the extractor's version; a newer extractor
re-reads everything. The itinerary is built at read time from those results
(`src/itinerary.rs`), so nothing derived is stored. One leg read twice (a
calendar entry and a PDF ticket) is merged when kind, reference and day agree
and train or flight numbers do not contradict. A wall time with no zone is
shown as written; a UTC instant with no zone is told by its station's clock.
Legs are gathered into trips and named at read time too (`src/away.rs`,
[`screens.md`](screens.md)).

**When legs need identities of their own** (offline sync, user notes):

- **`reservation`** — one leg or stay: `ulid`, `kind`, `provider`, `booking_ref`,
  `status`, start and end, from and to place, seat or room, the full extracted
  JSON-LD, `deleted_at`. Nothing hard-deletes.
- **Times are UTC plus the place's IANA zone.** A London→Paris leg departs in
  London time and arrives in Paris time, and the screen shows each in its own
  zone.
- **`document`** — what gets shown at a gate: PDF, pkpass, barcode payload and
  format. The original bytes are kept. The barcode is re-rendered from the
  payload rather than from a photo, so it scans.
- **`trip`** — a manual override of the trips derived.
- **`source_message`** — the Gmail id and which reservations it produced, so any
  row can be traced to its email.
- **Merging.** Two messages about one booking (confirmation, then exchange)
  merge on provider + booking ref + leg. kitinerary's merge rules decide what
  counts as the same leg.

## 5. Offline

The ticket must open with no signal: a station barrier, a plane, a border.
The itinerary and its tickets are kept on the phone twice: in the service
worker's cache, and as the app's own copy of the last answer
(`frontend/src/app/kept.ts`), so one opens when the worker has nothing. The
server is the only writer, so there is nothing to reconcile. Syncing edits
back (life's local-first pattern, `~/Code/life/docs/design/sync.md`) waits
for there being something to edit.

## 6. Out to the user

- **Calendar (not built; parked in the roadmap).** Each leg would be written
  to Nextcloud over CalDAV with ref and seat: events of ours can be corrected,
  where events Gmail makes cannot be edited through the API.
- **Live status.** Near departure the server follows each train in
  Transitous, which gathers the operators' real-time feeds, and the operators'
  delay emails fill in where it cannot: [`status.md`](status.md). Flights need a
  flight-status API; that one is open (§9).
- **Push** (phase 2). From the server, so it does not depend on 30 apps'
  notifications. The channel is open (§9).
- **Actions.** Deep links into the provider: check-in pages, a ride app with the
  destination filled in. They are launched, not replaced.

## 7. Non-goals

Booking through an aggregator: phase 3 books through each operator's own
website with your login ([`../roadmap.md`](../roadmap.md)). Booking rides: no
public API.
NFC transit tickets (Navigo, IDF Mobilités): they live on the phone's secure
element, and only the operator's app can load them. Loyalty balances.

## 8. First slice

Gmail read every 15 minutes → kitinerary → a read-only itinerary, the mail
nothing was found in, and the link's status. Offline is the service worker's
cache of the API for 30 days. The screens as they are:
[`screens.md`](screens.md).

**Real emails never enter this repository.** It will be public like the rest of
the fleet's apps, and a booking ref plus a surname is enough to manage a
booking. Tests use kitinerary's own test vectors or synthetic messages;
checks against real mail run against the live mailbox and commit nothing.

## 9. Open decisions

Open choices (the push channel, a flight-status API, how to share life's
CalDAV code) are tasks, beside the work that needs them: `task list`,
subjects starting `travel:`.

Settled: the Google client is "Xinutec Travel" in the Cloud project health
uses; kitinerary runs in the app image, from Debian's `libkitinerary-bin`.
