# travel — roadmap

## The goal

One simple app, on the Xinutec server, for all travel: what is booked, where
to be when, and in time booking itself. Free, without ads, with no interest in
making money. It reads mail read-only, and the data stays on the server.

It replaces the booking apps' everyday use: 34 of them on the phone at the
start, of which about 10 must stay (see "Out of scope").

## How it is built

- Simple over clever: a feature earns its place by an app it lets go.
- Free and open sources first: kitinerary, Wikidata, the operators' open APIs.
- Nothing guessed: what is not known shows as not known.
- Every piece of advice comes from a rule with its source, and a test.

## Phases

### Done — see what is booked, and when to go

Bookings from Gmail (kitinerary, and travel's own readers for Eurostar,
Trainline, SNCF, Booking.com and SWISS); tickets offline, from PDF tickets and
Wallet passes; one screen that says what matters now, and each trip as a line
([`design/screens.md`](design/screens.md)): where to be by when, from the
operator's own advice or a rule, then gates, then departure, and whether a
change still fits; live status for trains from Transitous, the boarding
country's feed for the departure ([`design/status.md`](design/status.md));
messages through ntfy for delays, platforms, cancellations, a change they
break and the time to leave; when to leave and how, from where the owner is
(OwnTracks, read from health), and the way between two stations, on foot or
across town by metro; the way home after a journey's last train, to a home set
in Settings; the commute on working days both ways, between home and a work
set in Settings, by TfL's live trains, timed by the owner's own walk from
health, with a message when it is in trouble; the mail nothing was found in,
by sender.

### 1. Complete the view

So the operators' apps can go.

- Readers for the senders that give nothing yet: the airlines but SWISS; and
  the operators' own delay emails (DB, SNCF, Air Canada) as a status.
- Flights as trains are: when to leave for the airport, live status, and
  messages. A SWISS delay is on the screen from its email.
- Trips in the calendar, over Nextcloud's CalDAV (parked: the view first).

### 2. Plan

One search instead of three apps: journeys across operators through
Transitous, the free, open, community-run European planner. A planned trip is
saved and shows on the itinerary like a booked one, marked as planned.

### 3. Book

Booking in the app, through each operator's own website with your own login,
as life already does for Waitrose and Asda. Two ways, chosen per operator:

- Server side: where the site's own API takes a session or token, the server
  calls it directly.
- On the phone: where the site must run in a browser (bot checks, signed
  requests), the Android app drives it in a hidden WebView, as life's
  ShopBridge does, and shows its login when it needs one.

Payment stays the operator's: their own checkout and card confirmation. The
ticket email comes back through Gmail and the trip turns from planned to
booked by itself. Buying from the operator directly: no middleman fee, no
aggregator account.

An operator not supported yet gets the hand-off: its booking page opens with
the route and date filled in.

### Later — pack

What to take on a trip, kept with the trip: a list per trip of what to bring,
with a check for each thing once it is packed. Some of it the app can suggest
from the trip itself (a passport for a border crossing, a charger, clothes for
the nights away); what only the traveller knows (a present for a birthday on
the trip) is added by hand, or by the assistant on the traveller's behalf when
it comes up in conversation, so it lands on the trip's list without a second
step. That needs a small write API for the list, used the way life's to-dos are
written from outside.

Not started; noted so the data model leaves room for it (a list belongs to a
trip, which is derived from its bookings and has no row of its own yet).

## Where the work is

Each phase's open work, with its detail, priority and what it waits for, is in
the task system: `task list`, subjects starting `travel:`. This file says what
and why; the tasks say what is next.

## Out of scope

- Aggregators' booking APIs: paid business contracts. Phase 3 books through
  the operators' own sites instead.
- Ride-hailing (Uber, Bolt, Lyft, Waymo, Freenow): there is no public booking
  API. A deep link with the destination filled in is as far as it goes.
- NFC transit tickets (Navigo, IDF Mobilités): they live on the phone's secure
  element, and only the operator's app can load them.
- Loyalty balances.
