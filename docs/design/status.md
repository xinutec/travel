# travel — live status

Roadmap phase 1, "live status for trains" ([`../roadmap.md`](../roadmap.md)):
a train that runs late shows its expected times and platform, and everything
that counts down (the Next card, the day strip, the change between trains)
counts to the expected time. The booked time stays visible beside it.

## What there is to work with

Measured 2026-12-03, on a TGV that left 45 minutes late.

**Transitous** (the open, community-run European planner the roadmap already
names for phase 2; a MOTIS server at `api.transitous.org`):

- `GET /api/v5/stoptimes?center=<lat>,<lon>&radius=<m>&time=<utc>&mode=HIGHSPEED_RAIL,LONG_DISTANCE,…`
  lists departures near a point, each with `tripShortName` (the train number),
  `scheduledDeparture`, `departure` (expected), `realTime`, `cancelled`,
  `track`, and a `tripId`. The late TGV was there as `9577`, scheduled 14:55Z,
  expected 15:40Z, `realTime: true`: the operator's own email said the same.
- `GET /api/v5/trip?tripId=…` gives the whole run: every stop with
  scheduled and expected times, platform (`track`), and `cancelled`. For the
  late TGV it predicted the arrival an hour late, at platform 10.
- A `tripId` holds the service date and the scheduled start
  (`20261203_15:55_fr-horaires-sncf_…`), so once found it is followed by id.
- One train can appear twice, from two feeds (the ICE 9590 from DB's and from
  SNCF's): prefer the copy with `realTime`, then the one with a platform.
- **The Eurostar feed's trips from London are an hour early** (written in
  London time, read as Paris time, so all year): 9018, booked 11:31 London
  (11:31Z), is listed at 10:31Z. Its trips from Paris are right (9047, 17:06
  Paris, listed 16:06Z). It has platforms and no real-time data. The client
  corrects this one known fault for trips that start in London (`MISREAD` in
  `transitous.rs`); a time as listed always wins, and the booked time must
  still match, so the correction lapses by itself if the feed is fixed.
- **Eurostar's confirmations name no train number.** Such a leg is matched by
  operator (`agencyName`), boarding station and booked minute instead, and
  keyed by its departure time.

**The operators' emails** (all already in the mailbox):

| Sender | Says | Shape |
|---|---|---|
| Eurostar `noreply@eurostar.com` | "is delayed (ref …)": train number, date, new departure and arrival ("around 18:07 … around 19:48"), or only the arrival when the delay starts on the way | English prose, one per change |
| Trainline `comms.trainline.com` | "Your train is delayed": destination, new departure ("partira finalement à 16:40") | French or English prose, no train number |
| SNCF `infos.sncf-voyageurs.com` | train number, date, and either a new time or a note ("about 15 minutes longer") | bilingual prose |
| DB `deutschebahn.com` | train, station, scheduled and new time, platform, for every leg of the journey | structured text |
| SWISS, Air Canada | flight delays | prose |

Email is late (it is sent when someone at the operator decides to) and says
less. It is the source where the open data is wrong or absent: Eurostar now,
and flights.

## Rules

- **Never a guess.** A status attaches to a leg only when Transitous's
  *scheduled* departure at the boarding station equals the booked one, to the
  minute (after a known feed's correction), and the train number agrees. A
  feed that is wrong in an unknown way then gives no status, not a wrong one.
- **The booked time is kept.** A status is a separate layer: the leg says
  "15:55" and the status says "expected 16:40, platform 10, checked 14:52".
  Neither overwrites the other.
- **Every status says where it came from and when.** "Transitous, 2 min ago";
  "Eurostar email, 15:30". A status older than its poll interval says so.
- **Real time or timetable.** `realTime: false` is the timetable, not a
  confirmation that the train is on time; the screen does not say "on time"
  for it.

## Design

**Backend.**

- `src/status/mod.rs`: `Status { source, checked_at, departure: Option<Call>,
  arrival: Option<Call>, cancelled }`, `Call { scheduled, expected, track,
  real_time }`. Sent with each leg as `leg.status: Option<Status>`.
- `src/status/transitous.rs`, the client:
  - `find(leg)` → the trip id: `stoptimes` at the boarding place (`from.geo`,
    radius 500 m; without geo, the station name through `geocode`, stop type
    only) from 5 min before the booked departure, rail modes, then the
    matching rule above.
  - `follow(trip_id, leg)` → the `Status`: the boarding and alighting stops
    in the trip, picked by place (nearest to `from.geo` / `to.geo`, else by
    name).
  - Its own User-Agent naming the software generically, a 10 s timeout,
    errors kept as the status's error, never thrown into the itinerary.
- A table `leg_status (owner, leg_key, trip_id, status JSON, checked_at,
  error)`. `leg_key` is kind + reference + day + train number: stable across
  re-reads of the mail, unlike a message id.
- A poller beside the Gmail one, per train leg:
  - from 24 h before departure: once an hour (platforms, cancellations);
  - from 3 h before departure until the expected arrival: every 2 minutes;
  - after arrival: not at all.
  That is a few calls per leg per poll and a handful of legs: well inside
  fair use of a community service.
- `/api/itinerary` joins `leg_status` onto the legs. It never calls out.

**Email (the second source).** Readers in the style of `src/eurostar.rs` for
delay mail: they produce *status* JSON, not legs, and travel's own markup
key marks it (`travel:status`) so the merge applies it to the leg with the
same reference and train (or, for Trainline, the same destination and day).
Eurostar first, because Transitous cannot serve it; then DB (structured,
with platforms), Trainline, SNCF. Their senders join the Gmail query
(`comms.trainline.com`, `deutschebahn.com` and `info.aircanada.com` are not in
it yet). Where both sources speak, the newer one wins; Transitous's real-time
call is always newer than a mail about the same train.

**Frontend.**

- The leg card: the booked time struck through and the expected time beside
  it in the error colour when it differs ("~~15:55~~ 16:40"), the platform,
  "+45 min", and a line "Transitous · 2 min ago" or "Eurostar email · 15:30".
  Cancelled by status is shown like a cancelled booking.
- `timeline.ts` reads one time for each leg: expected if there is a status,
  booked otherwise. The Next card, the day strip, the change time and
  `isPast` all go through it, so a late train is neither past nor gone. A
  change made short by a delay is called out against the operator's
  minimum (the rules table already has Eurostar's gates).
- Offline: the status comes with the cached itinerary and shows its age.

## Slices

1. **Transitous for trains** — client, matching, table, poller, the card and
   `timeline.ts`. Tests: the matching rule against recorded `stoptimes` and
   `trip` answers (invented trains, the shapes measured above), including
   Eurostar's hour (no status), the duplicate feed, a cancelled call, and no
   geo. Done when a late train on the phone shows its expected time and
   platform, and the countdown follows it.
2. **Eurostar delay mail** — the reader, the merge, a test on an invented
   message of the measured shape. Done when a Eurostar delay shows from the
   mail.
3. **DB, Trainline, SNCF mail; flights** as they turn up.
4. **Low priority: operator notices without a time** (SNCF's "border checks,
   about 15 minutes longer") as a line of the operator's text on the leg.
   Times and platforms come first.

Push when a status changes is phase 1's "push when it is time to leave"; it
reads from the same table.
