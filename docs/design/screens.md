# travel — the screens

One screen answers the question of the moment: when to leave, where to be, when
you are there. What else is booked is under it, and the details of anything are
one tap away.

## What it keeps to

- **It comes to you.** Trouble on the way to work is sent as a message, once,
  with what to do. A normal day is silent, so silence means all is well
  (`src/commute/warn.rs`).
- **One thing is large.** A clock time or a few words, readable while walking.
  Beside it, how long until then and what follows from it.
- **Answers, not data.** "You'll make your next train", then the minutes behind
  it. "Minor delays, but not on your stretch", then TfL's words on a tap.
- **Red means something is wrong**, and nothing else is red: a train running
  late, a change that no longer fits, a line in trouble. Green means it was
  checked and is well. Every other colour is a railway's or a Tube line's, the
  same wherever it is drawn (`frontend/src/app/colour.ts`).
- **What is not known is said so.** TfL's status missing, a live board silent, a
  train no longer looked up, no signal: each has its sentence, and none looks
  like good news.

## The moment

`frontend/src/app/moment.ts` decides, from the bookings, the commute and the
clock, in this order:

1. On a booked train: when it is in, and whether the next one is still made.
2. After a journey's last train: when the owner is home.
3. At an event: when it ends, with the ticket.
4. At the station, or due there: the gates or the departure, with the ticket on
   the screen. A tap makes it as large and bright as the phone can.
5. Before a departure whose setting off is less than four hours away: when to
   leave.
6. The commute, while the server plans one.
7. The next departure today or tomorrow; between two days of a trip, until when
   they are there; else how long until the next trip.

Below that: the rest of the day as a line, the trips booked, what is past.

A trip can be walked through screen by screen (▶ on its page), before it or
after: the same moments, each at a time while it lasts, by the clock of where
the traveller then is (`frontend/src/app/walk-through.ts`). What the server only
knows live, the commute and being at the station, is not in it.

## The line

One shape for every way of getting somewhere: a ring where it stops, dots on
foot, a solid line on a ride in its colour, filled as far as the owner is.
Across the screen it is one ride or the commute (`way-track`), downwards a day
(`day-line`), and on a trip's card the whole trip (`trip-strokes`).

A row of the day opens to its booking: reference, fare, why to be there by
then, where its times are from; or to the walk between two stations.

## Times

Each is on the clock of its own place. Where that clock is not the one before
it, or at the start not the reader's, the line says whose it is ("Paris time").
A wall time that came without a zone is shown as written.

## Trips

Bookings are gathered into times away on the server (`src/away.rs`): from
leaving home until being home again. Each is named after the place farthest
from home that a ride went to; after the country, when the nights were spent
where no booked ride went; an evening out by itself. A station's town is read
off its name (`src/towns.rs`), an airport's from its code (`src/airports.rs`).

## With no signal

The last answer is shown with its time. Whether an answer is old is told by the
date the server gave it: the service worker answers from its cache as if online
(`frontend/src/app/itinerary.ts`).

## Checked

Each moment is a case in `frontend/e2e/moments.ts`, rendered at phone width:
what it says, that nothing overlaps or spills, also with large text, and that
every text and colour stands out from what it is on, light and dark.
