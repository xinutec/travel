import { lineColour, rideColour } from './colour';
import { Call, Leave, Leg, Walk } from './models';
import { gatesClose, legId, legName, placeName } from './names';
import { duration, isRide, onwardOf, samePlace } from './timeline';
import {
  Clock,
  city,
  clockAt,
  clockIn,
  dayIn,
  dayKey,
  dayWord,
  daysFrom,
  isCancelled,
  late,
  sameClock,
  weekday,
} from './when';

/** What a fact says: something to know, a detail, all well, or something wrong. */
type Tone = 'plain' | 'soft' | 'ok' | 'act';

interface Fact {
  text: string;
  tone: Tone;
}

/** One stop of a day's line. */
export interface Row {
  /** The same across refreshes, so an open row stays open. */
  id: string;
  /** When, on the clock there. */
  clock: Clock;
  /** The time is not the booked one. */
  moved: boolean;
  title: string;
  facts: Fact[];
  /** How the line goes on: on a ride, on foot (or waiting), or not. */
  onward: 'ride' | 'walk' | 'end';
  /** The line's colour here; none for a place that is not a ride's. */
  colour: string | null;
  /** How much of the way to the next row is behind you, 0 to 1. */
  done: number;
  past: boolean;
  cancelled: boolean;
  /** The walk from here to the next station. */
  walk: Walk | null;
  /** The booking this row is, for its ticket and its details. */
  leg: Leg | null;
}

/** A row before it is known what follows it and what is past. */
type Draft = Partial<Row> & Pick<Row, 'id' | 'title' | 'clock'>;

const plain = (text: string): Fact => ({ text, tone: 'plain' });
const soft = (text: string): Fact => ({ text, tone: 'soft' });
const cancelledFact: Fact = { text: 'cancelled', tone: 'act' };

/** How a call runs: late, and its platform. */
function running(call: Call | null | undefined): Fact[] {
  const facts: Fact[] = [];
  const minutes = late(call);
  if (minutes) facts.push({ text: `${duration(minutes)} late`, tone: 'act' });
  if (call?.track) {
    const was = call.scheduled_track;
    facts.push(
      was && was !== call.track
        ? { text: `platform ${call.track}, not ${was}`, tone: 'act' }
        : soft(`platform ${call.track}`),
    );
  }
  return facts;
}

/** The change to a ride: "11 min walk", then what is left over, "1 h 40 to
 *  spare". */
function margin({ walk, change }: Leg): Fact[] {
  if (!change) return [];
  const { spare } = change;
  return [
    ...(walk ? [soft(`${duration(walk.minutes)} walk`)] : []),
    spare < 0 ? { text: `${duration(-spare)} short`, tone: 'act' } : { text: `${duration(spare)} to spare`, tone: 'ok' },
  ];
}

/** An instant as a clock in a zone. */
const clock = (at: string | null, zone: string): Clock => ({ time: at ? clockIn(at, zone) : '', zone, at });

/** A way across town, to a journey's first station or home from its last: its
 *  ride (`facts` under it), and where it ends. */
function across(way: Leave, id: string, zone: string, facts: Fact[], end: Omit<Draft, 'clock'>): Draft[] {
  const { ride } = way;
  const start: Draft = ride
    ? {
        id: `${id}|ride`,
        title: [ride.line, ...way.then].join(', then '),
        clock: clock(ride.at, zone),
        facts: [plain(`from ${ride.from}`), ...facts],
        colour: lineColour(ride.line),
        onward: 'ride',
      }
    : { id: `${id}|walk`, title: 'On foot', clock: clock(way.at, zone) };
  return [start, { colour: start.colour ?? null, ...end, clock: clock(way.arrives, zone) }];
}

/** When a station expects you: "be there by 09:01". */
function deadlines(leg: Leg, zone: string): Fact[] {
  const due = leg.be_there;
  if (!due || due.source === 'departure') return [];
  const gates = due.gates ? [soft(`${gatesClose(leg).toLowerCase()} ${clockIn(due.gates, zone)}`)] : [];
  return [soft(`be there by ${clockIn(due.utc, zone)}`), ...gates];
}

/** A ride: the way to its station when planned, its two ends, the change after
 *  it, and the way home once it is the journey's last. `above` is the station
 *  the line is at already. */
function ride(leg: Leg, above: Leg['to'], legs: Leg[], now: Date, reader: string): Draft[] {
  const id = legId(leg);
  const colour = rideColour(leg);
  const from = clockAt(leg.starts, leg.status?.departure, reader);
  const to = clockAt(leg.ends, leg.status?.arrival, reader);
  const zone = from.zone ?? reader;
  const cancelled = isCancelled(leg);
  const there = cancelled ? null : leg.to;

  // The way there matters until it is behind: at the station, or gone.
  const toGo = !cancelled && !leg.here_until && !!from.at && now < new Date(from.at);
  const planned = toGo ? leg.leave : null;
  // At a change the minutes to spare say it, but for one across town.
  const due = planned || !leg.change ? deadlines(leg, zone) : [];
  const approach = planned
    ? across(planned, `${id}|to`, zone, [soft(`leave at ${clockIn(planned.at, zone)}`)], {
        id: `${id}|there`,
        title: placeName(leg.from),
        facts: due,
      })
    : [];

  // The station, unless the row above is that station.
  const named = planned ? leg.from : above;
  const at = leg.from && !samePlace(named, leg.from) ? [plain(`from ${placeName(leg.from)}`)] : [];
  const starts: Draft = {
    id,
    title: legName(leg),
    clock: from,
    moved: !!late(leg.status?.departure),
    facts: cancelled
      ? [cancelledFact, ...at]
      : [...at, ...running(leg.status?.departure), ...(leg.seat ? [soft(leg.seat)] : []), ...(planned ? [] : due)],
    onward: there ? 'ride' : 'end',
    colour: cancelled ? null : colour,
    cancelled,
    leg,
  };
  if (!there) return [...approach, starts];

  const onward = onwardOf(leg, legs);
  const day = dayKey(leg.starts, reader);
  const overnight = to.at && dayIn(to.at, to.zone ?? reader) > day;
  const ends: Draft = {
    id: `${id}|end`,
    title: placeName(there),
    clock: to,
    moved: !!late(leg.status?.arrival),
    facts: [
      ...(overnight ? [plain('the next day')] : []),
      ...running(leg.status?.arrival),
      ...(onward ? margin(onward) : []),
    ],
    colour,
    walk: onward?.walk ?? null,
  };
  const way = leg.home_way;
  const home =
    way && (!way.until || now < new Date(way.until))
      ? across(way, `${id}|on`, to.zone ?? reader, [], { id: `${id}|home`, title: 'Home' })
      : [];
  return [...approach, starts, ends, ...home];
}

/** Until which day a stay beginning on `day` is, as said on `today`. */
function lasting(day: string, last: string, today: string): string {
  if (day === today) return dayWord(last, today);
  return daysFrom(day, last) < 7 ? weekday(last) : dayWord(last, day);
}

/** A stay, on the day it begins or the day it ends. */
function stay(leg: Leg, day: string, today: string, reader: string): Draft {
  const leaving = dayKey(leg.starts, reader) !== day;
  const hour = clockAt(leaving ? leg.ends : leg.starts, null, reader).time;
  const last = dayKey(leg.ends, reader);
  const address = placeName(leg.to);
  const facts = leaving
    ? [soft(hour ? `check out by ${hour}` : 'check out')]
    : [
        ...(last ? [soft(`until ${lasting(day, last, today)}`)] : []),
        ...(hour ? [soft(`check in from ${hour}`)] : []),
        ...(address && address !== leg.name ? [soft(address)] : []),
      ];
  return {
    id: `${legId(leg)}|${leaving ? 'out' : 'in'}`,
    title: legName(leg),
    // A deadline, not a moment: said in words, not beside the line.
    clock: { time: '', zone: null, at: null },
    facts: isCancelled(leg) ? [cancelledFact] : facts,
    cancelled: isCancelled(leg),
    leg,
  };
}

/** An event, a day ticket, or any other booking. */
function other(leg: Leg, reader: string): Draft {
  const { time: ends } = clockAt(leg.ends, null, reader);
  const where = placeName(leg.to);
  const facts = [
    ...(where && where !== leg.name ? [soft(where)] : []),
    ...(ends ? [soft(`until ${ends}`)] : []),
    ...(leg.seat ? [soft(leg.seat)] : []),
  ];
  return {
    id: legId(leg),
    title: legName(leg),
    clock: clockAt(leg.starts, null, reader),
    facts: isCancelled(leg) ? [cancelledFact] : facts,
    cancelled: isCancelled(leg),
    leg,
  };
}

/** The day's bookings in the order they are lived: out of the last bed, the
 *  day's rides and events, and into the next bed once the last ride is in. */
function drafts(legs: Leg[], day: string, now: Date, reader: string): Draft[] {
  const starting = legs.filter((l) => dayKey(l.starts, reader) === day);
  const beds = starting.filter((l) => l.kind === 'lodging');
  const again = (l: Leg) => beds.some((b) => b.name === l.name);
  const left = legs.filter(
    (l) => l.kind === 'lodging' && !starting.includes(l) && dayKey(l.ends, reader) === day && !again(l),
  );
  const hour = (l: Leg) => !!clockAt(l.starts, null, reader).time;
  const others = starting.filter((l) => l.kind !== 'lodging');
  // One with no hour comes after those that have one.
  const rest = [...others.filter(hour), ...others.filter((l) => !hour(l))];
  const lastRide = rest.map(isRide).lastIndexOf(true) + 1;
  const today = dayIn(now, reader);
  const stops = left.map((l) => stay(l, day, today, reader));
  let arrived: Leg['to'] = null;
  for (const l of rest.slice(0, lastRide)) {
    stops.push(...(isRide(l) ? ride(l, arrived, legs, now, reader) : [other(l, reader)]));
    arrived = isRide(l) && !isCancelled(l) ? l.to : null;
  }
  return [
    ...stops,
    ...beds.map((l) => stay(l, day, today, reader)),
    ...rest.slice(lastRide).map((l) => other(l, reader)),
  ];
}

/** One day of a trip as a line of stops, each on the clock of its own place. */
export function dayLine(legs: Leg[], day: string, now: Date, reader: string): Row[] {
  const stops = drafts(legs, day, now, reader);
  const today = dayIn(now, reader);
  const rows = stops.map(
    (d, i): Row => ({
      moved: false,
      facts: [],
      onward: i < stops.length - 1 && !d.cancelled ? 'walk' : 'end',
      colour: null,
      cancelled: false,
      walk: null,
      leg: null,
      ...d,
      past: d.clock.at ? new Date(d.clock.at) <= now : day < today,
      done: 0,
    }),
  );
  return rows.map((row, i) => ({ ...row, done: done(row, rows.at(i + 1), now) }));
}

/** How far now is along the way from one row to the next. */
function done(row: Row, next: Row | undefined, now: Date): number {
  if (!next || !row.past) return 0;
  if (next.past) return 1;
  const [from, to] = [row.clock.at, next.clock.at];
  if (row.onward !== 'ride' || !from || !to) return 0;
  return (now.getTime() - Date.parse(from)) / (Date.parse(to) - Date.parse(from));
}

/** The rows still ahead. */
export function ahead(rows: Row[]): Row[] {
  const first = rows.findIndex((r) => !r.past);
  return first < 0 ? [] : rows.slice(first);
}

/** The rows below the one with this id: what it says is said elsewhere. */
export function below(rows: Row[], id: string): Row[] {
  return rows.slice(rows.findIndex((r) => r.id === id) + 1);
}

/** Before which rows the clock changes, and whose it is from there: by row id,
 *  "Paris time". The reader's own clock goes without saying. */
export function clockChanges(rows: Row[], reader: string): Map<string, string> {
  const changes = new Map<string, string>();
  let zone = reader;
  for (const { id, clock } of rows) {
    if (!clock.zone || !clock.at) continue;
    if (!sameClock(clock.at, clock.zone, zone)) changes.set(id, `${city(clock.zone)} time`);
    zone = clock.zone;
  }
  return changes;
}

/** The days of a trip on which something begins or ends. */
export function daysOf(legs: Leg[], reader: string): string[] {
  const days = legs.flatMap((l) => [dayKey(l.starts, reader), l.kind === 'lodging' ? dayKey(l.ends, reader) : '']);
  return [...new Set(days.filter(Boolean))].sort();
}

/** What a booking opens to: each a label and its words. */
export function details(leg: Leg, reader: string): [string, string][] {
  const zone = leg.starts.zone ?? reader;
  const booked = (w: Leg['starts']) => clockAt(w, null, reader).time;
  const moved = !!late(leg.status?.departure) || !!late(leg.status?.arrival);
  const due = leg.be_there;
  const why = due?.source === 'operator' ? `as ${leg.provider ?? 'the operator'} asked` : due?.says;
  const s = leg.status;
  const all: [string, string | null | undefined][] = [
    ['Booking', leg.reference],
    ['Ticket', leg.ticket],
    ['With', leg.provider && !legName(leg).includes(leg.provider) ? leg.provider : null],
    ['Booked for', moved ? `${booked(leg.starts)}, in at ${booked(leg.ends)}` : null],
    ['Be there', due && why ? `by ${clockIn(due.utc, zone)}: ${why}` : null],
    ['Times', s ? `${s.real_time ? 'live' : 'timetable'}, from ${s.source} at ${clockIn(s.checked_at, reader)}` : null],
  ];
  return all.filter((d): d is [string, string] => !!d[1]);
}
