# travel — live status

Roadmap phase 1, "live status for trains" ([`../roadmap.md`](../roadmap.md)):
a train that runs late shows its expected times and platform, and everything
that counts down (the answer on the screen, the day's line, the change between
trains) counts to the expected time. The booked time is a tap away.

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
  SNCF's; DB's names it "ICE 9590", SNCF's "9590", and both are the booked
  number). The run followed is the copy that reaches the destination (DB's
  ends at Strasbourg), then the one with `realTime`, then with a platform.
  **The departure comes from the boarding country's feed** when the run
  followed is another country's: on 6 December 2026 SNCF's copy carried a
  flat 30 minutes from Frankfurt that DB had not measured (DB: 17 at
  Karlsruhe). From three hours before, that copy is looked for until found
  and kept beside the run (`leg_status.board_trip_id`).
- A delay moves the leave plan only once it passes an hour: delays change.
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
| Trainline `comms.trainline.com` | "Your train is delayed": the journey's day, each end's booked time and station, and its new time | HTML in English (the plain-text part is French and says less), no booking reference or train number |
| SNCF `infos.sncf-voyageurs.com` | train number, date, and either a new time or a note ("about 15 minutes longer") | bilingual prose |
| DB `deutschebahn.com` | train, station, scheduled and new time, platform, for every leg of the journey | structured text |
| SWISS `information.swiss.com` | "Delay of your flight": the flight, its old times and its new ones | HTML, each value after its label |
| Air Canada | flight delays | prose |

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

**Backend** (`src/status/`).

- `Status { source, checked_at, departure, arrival, cancelled, real_time }`,
  each end a `Call { scheduled, expected, track, scheduled_track, cancelled }`,
  sent with each leg as `leg.status`.
- `transitous.rs`: `find` looks the train up once, at the boarding place
  (coordinates, else the station by name), from just before the booked time
  over six hours of expected departures, rail modes only; `pick` and `read`
  hold the matching rules; `follow` reads the run by its trip id. A train
  with no number in its booking is matched by operator, station and minute.
- `leg_status` keeps the last status per leg key (kind, booking, day, train
  number or departure time); a failed look-up keeps the last good status and
  records its error. Every look-up is also added to the history
  ([overview](overview.md)).
- `poll.rs`: hourly from a day before departure, every two minutes from three
  hours before until the expected arrival, then never.
- `/api/itinerary` joins the stored status onto the legs; it never calls out.

**Email.** Operators' delay mails are read like other mail into a status
(`x-travel-status`, folded onto the leg with the same booking and day by the
itinerary merge). Of an email and a look-up, the newer word on how the train
runs wins (`status::newer`). A timetable without real-time data, all that
Transitous has of Eurostar, is no such word: looked up every two minutes, it
only adds its platforms to what the email said. Eurostar's, Trainline's and
SWISS's are read now. Trainline's names no booking: its HTML gives the journey's
day, each end's booked wall time and station and the new time; it attaches to
the one train booked then, between those stations, with the new times placed in
that train's zones, or to none.

**Messages** (`src/alerts.rs`). Each minute, what is known of a train being
followed, by a look-up or an email, is held against what the owner was last
told of it (`leg_status.notified`): a delay that has moved five minutes, another
platform, a cancellation. A delay's message goes on to what one asks next,
whether the change after it is still made. When that turns, it is the message:
"You'll probably miss" the next train, which leaves, or closes its gates, before
the owner can be there; "You may miss" one they reach later than it asks for;
and that they make it after all, once it holds with five minutes in hand. The
minutes are the screen's own ([overview](overview.md), a change of trains). A
delay with no word on the arrival promises nothing. Which train to take instead
is not said: the planner does not know of check-in, nor what a ticket is good
for.

**Frontend.** One time per leg for everything that counts down (`leavesAt`,
`arrivesAt` in `when.ts`): what is next, the ride under way, the day's line and
its changes, and past or upcoming. "Be there by" and the gates stay on the
booked time, as a delay can shrink again. The line shows the expected time, how
late that is and the platform (marked when changed); the booking opens to the
booked time, the source, and when it was checked. A look-up that has stopped is
said ("Train times as of …").

## Open work

In the task system: `task list`, subjects starting `travel:` (more delay
mails, flights, notices).
