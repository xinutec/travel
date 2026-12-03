import { Geo, Leg } from './models';
import { arrivesAt, clockIn, isCancelled, leavesAt } from './when';

/** A leg placed on a day's strip, in the reader's own hours (0–24). */
export interface Segment {
  leg: Leg;
  from: number;
  to: number;
  label: string;
}

/** The time between two legs of one day, and whether the station changes. */
export interface Change {
  from: number;
  to: number;
  minutes: number;
  /** "Paris Gare du Nord → Paris Est" when it does. */
  walk: string | null;
  /** Whether the change is long enough, by the next train's own deadline. */
  connection: Connection | null;
}

/** What a change has to fit: the walk, then the next train's deadline. */
export interface Connection {
  /** When to be at the next train's station, booked: its operator's advice
   *  or rule, else its departure. */
  deadline: Date;
  /** Where the deadline comes from. */
  source: Source;
  /** The rule's own words, when a rule decided it. */
  says: string | null;
  /** The walk between two stations, estimated, in minutes; `null` at one
   *  station, or where a station is not placed. */
  walk: number | null;
  /** Minutes left after arriving (as expected) and walking; below zero, the
   *  change is too short. */
  spare: number;
  /** The train it connects to. */
  onward: Leg;
}

export interface Strip {
  /** The reader's local midnight the hours count from. */
  day: Date;
  start: number;
  end: number;
  segments: Segment[];
  changes: Change[];
}

/** Hours since the reader's local midnight of `day`, for an instant. */
function hourOf(utc: string, day: Date): number {
  return (Date.parse(utc) - day.getTime()) / 3_600_000;
}

/**
 * One day's legs on a strip. Only legs whose start and end are fixed instants
 * are placed: a wall time without a zone has no place on a clock, and is left
 * to its card. `null` when nothing can be placed.
 */
export function strip(legs: Leg[]): Strip | null {
  const placed = legs.flatMap((leg) => {
    const [leaves, arrives] = [leavesAt(leg), arrivesAt(leg)];
    return leaves && arrives ? [{ leg, leaves, arrives }] : [];
  });
  if (!placed.length) return null;
  const first = new Date(placed[0].leaves);
  const day = new Date(first.getFullYear(), first.getMonth(), first.getDate());
  // As they run: a late train sits where it will be, and its change shrinks.
  const segments = placed.map(({ leg, leaves, arrives }) => ({
    leg,
    from: hourOf(leaves, day),
    to: hourOf(arrives, day),
    label: leg.name ?? leg.provider ?? leg.kind,
  }));
  const changes: Change[] = [];
  for (let i = 1; i < segments.length; i++) {
    const a = segments[i - 1];
    const b = segments[i];
    if (b.from < a.to) continue;
    const there = a.leg.to?.name;
    const next = b.leg.from?.name;
    changes.push({
      from: a.to,
      to: b.from,
      minutes: Math.round((b.from - a.to) * 60),
      walk: there && next && there.toLowerCase() !== next.toLowerCase() ? `${there} → ${next}` : null,
      connection: connection(a.leg, b.leg),
    });
  }
  // At least 07–21, widened to whole hours around what is placed.
  const start = Math.min(7, Math.floor(Math.min(...segments.map((s) => s.from))));
  const end = Math.max(21, Math.ceil(Math.max(...segments.map((s) => s.to))));
  return { day, start, end, segments, changes };
}

/**
 * Where now falls on a strip, in its hours: `null` unless the strip is
 * today's, and held to its ends so the shading never spills off the bar.
 */
export function elapsed(s: Strip, now: Date): number | null {
  if (s.day.toDateString() !== now.toDateString()) return null;
  return Math.min(s.end, Math.max(s.start, hourOf(now.toISOString(), s.day)));
}

/** "1 h 04", "45 min". */
export function duration(minutes: number): string {
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h ? `${h} h ${String(m).padStart(2, '0')}` : `${m} min`;
}

/** Where the "be there by" time comes from, said on the card. */
export type Source =
  /** The operator's own advice for this trip (Eurostar's "Essential info"). */
  | 'operator'
  /** An operator's general advice, from [`RULES`]. */
  | 'rule'
  /** No advice known: the departure itself. */
  | 'departure';

/**
 * How early an operator asks you to be at the station, where it says so in
 * general. The trip's own advice, when an email gave one, always wins.
 */
interface Rule {
  provider: string;
  /** The zone of the station it leaves from. */
  zone: string;
  /** Applies only to a fare whose name matches. */
  fare?: RegExp;
  minutes: number;
  /** How the card says where the number came from. */
  says: string;
}

const RULES: Rule[] = [
  // Eurostar's check-in page: London, Standard and Plus 75–90 min, Premier 30;
  // Brussels, Standard and Plus 45–60. The lower bound, as Eurostar's own
  // emails ask for it (10:16 for 11:31).
  { provider: 'Eurostar', zone: 'Europe/London', fare: /premier/i, minutes: 30, says: 'Eurostar’s usual for Premier' },
  { provider: 'Eurostar', zone: 'Europe/London', minutes: 75, says: 'Eurostar’s usual from London' },
  { provider: 'Eurostar', zone: 'Europe/Brussels', minutes: 45, says: 'Eurostar’s usual from Brussels' },
  // Paris: the page is unclear (one says "at least 30"); Eurostar's own emails
  // asked for 60 and 65 minutes before 18:02 departures from Gare du Nord.
  { provider: 'Eurostar', zone: 'Europe/Paris', minutes: 60, says: 'Eurostar’s usual from Paris' },
];

function rule(leg: Leg): Rule | null {
  return (
    RULES.find(
      (r) =>
        r.provider === leg.provider &&
        r.zone === leg.starts.zone &&
        (!r.fare || r.fare.test(leg.ticket ?? '')),
    ) ?? null
  );
}

/**
 * When the gates close, where an operator says so: Eurostar's check-in page,
 * 30 minutes before departure (15 for Premier) in London and Brussels.
 */
interface Gates {
  provider: string;
  zone: string;
  fare?: RegExp;
  minutes: number;
}

const GATES: Gates[] = [
  { provider: 'Eurostar', zone: 'Europe/London', fare: /premier/i, minutes: 15 },
  { provider: 'Eurostar', zone: 'Europe/London', minutes: 30 },
  { provider: 'Eurostar', zone: 'Europe/Brussels', fare: /premier/i, minutes: 15 },
  { provider: 'Eurostar', zone: 'Europe/Brussels', minutes: 30 },
];

/** The deadlines of one departure, in order; the card shows the first still ahead. */
export type Stage = 'arrive' | 'gates' | 'departs';

export interface Next {
  leg: Leg;
  /** Which deadline is next. */
  stage: Stage;
  /** That deadline. */
  at: Date;
  /** The instant to be at the station (the `arrive` deadline). */
  beThere: Date;
  source: Source;
  /** The rule's own words, when a rule decided it. */
  says: string | null;
  station: string | null;
  /** The phone is at the station it leaves from. */
  here: boolean;
}

/** Where the phone is, and how sure it is, in metres. */
export interface Fix {
  lat: number;
  lon: number;
  accuracy: number;
}

/** Metres between two points on the Earth (haversine). */
export function metres(a: Geo, b: Geo): number {
  const r = 6_371_000;
  const rad = (d: number) => (d * Math.PI) / 180;
  const dLat = rad(b.lat - a.lat);
  const dLon = rad(b.lon - a.lon);
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(rad(a.lat)) * Math.cos(rad(b.lat)) * Math.sin(dLon / 2) ** 2;
  return 2 * r * Math.asin(Math.sqrt(h));
}

/** How near counts as at a station: a big station's far entrance is ~300 m out. */
const AT_STATION_M = 400;
/** A fix vaguer than this says nothing about which building you are in. */
const USEFUL_FIX_M = 1_000;

/** Whether a fix puts the phone at a place. Unknown counts as not there. */
export function at(place: Geo | null | undefined, fix: Fix | null): boolean {
  if (!place || !fix || fix.accuracy > USEFUL_FIX_M) return false;
  return metres(place, fix) <= Math.max(AT_STATION_M, fix.accuracy);
}

/**
 * The operator's advice as an instant. The advice is a wall time at the
 * departure station, so it shares the departure's offset when it has none of
 * its own.
 */
function advised(leg: Leg): Date | null {
  const a = leg.arrive_by;
  if (a.utc) return new Date(a.utc);
  const { local, utc } = leg.starts;
  if (!a.local || !local?.includes('T') || !utc) return null;
  const offset = Date.parse(`${local}:00Z`) - Date.parse(utc);
  return new Date(Date.parse(`${a.local}:00Z`) - offset);
}

/**
 * When to be at a leg's station, by the booked time: the operator's advice
 * for this trip, else its rule, else the departure itself.
 */
function beThere(leg: Leg): Pick<Next, 'beThere' | 'source' | 'says'> | null {
  if (!leg.starts.utc) return null;
  const booked = new Date(Date.parse(leg.starts.utc));
  const own = advised(leg);
  if (own) return { beThere: own, source: 'operator', says: null };
  const r = rule(leg);
  if (r) return { beThere: new Date(booked.getTime() - r.minutes * 60_000), source: 'rule', says: r.says };
  return { beThere: booked, source: 'departure', says: null };
}

/** Walking between stations: the straight line, ×1.4 for the streets, at
 *  5 km/h. An estimate, and said as one. */
const STREETS = 1.4;
const WALK_M_PER_MIN = 5_000 / 60;

/**
 * Whether a change from `a` to `b` is long enough: from `a`'s expected
 * arrival, less the walk between stations, to `b`'s deadline. `null` when
 * either time is unknown.
 */
export function connection(a: Leg, b: Leg): Connection | null {
  const arrives = arrivesAt(a);
  const due = beThere(b);
  if (!arrives || !due) return null;
  const there = a.to?.name.toLowerCase();
  const same = !!there && there === b.from?.name.toLowerCase();
  const [x, y] = [a.to?.geo, b.from?.geo];
  const walk = same || !x || !y ? null : Math.ceil((metres(x, y) * STREETS) / WALK_M_PER_MIN);
  const spare = Math.floor((due.beThere.getTime() - Date.parse(arrives)) / 60_000) - (walk ?? 0);
  return { deadline: due.beThere, source: due.source, says: due.says, walk, spare, onward: b };
}

/**
 * A connection in a sentence: "1 h 06 to spare · at Paris Gare du Nord by
 * 16:06 (Eurostar’s usual from Paris), after a ~9 min walk"; "3 min short · …".
 * The deadline is in the onward station's own time.
 */
export function fits(c: Connection): string {
  const margin = c.spare < 0 ? `${duration(-c.spare)} short` : `${duration(c.spare)} to spare`;
  const station = c.onward.from?.name;
  const clock = clockIn(c.deadline.toISOString(), c.onward.starts.zone);
  const by =
    c.source === 'departure'
      ? `${c.onward.name ?? c.onward.provider ?? 'it'} is booked to leave at ${clock}`
      : `at ${station ?? 'the station'} by ${clock}` +
        (c.source === 'operator' ? `, as ${c.onward.provider ?? 'the operator'} asked` : ` (${c.says})`);
  const walk = c.walk ? `, after a ~${c.walk} min walk` : '';
  return `${margin} · ${by}${walk}`;
}

/**
 * The first leg that has not left yet, with when to be there and why. It
 * leaves at its expected time; being there and the gates stay on the booked
 * one, as a delay can shrink again.
 */
export function next(legs: Leg[], now: Date, fix: Fix | null = null): Next | null {
  const leg = legs.find((l) => {
    const t = leavesAt(l);
    return t && Date.parse(t) > now.getTime() && !isCancelled(l);
  });
  const leaves = leg && leavesAt(leg);
  if (!leg || !leaves) return null;
  const departs = new Date(Date.parse(leaves));
  const booked = leg.starts.utc ? new Date(Date.parse(leg.starts.utc)) : departs;
  const station = leg.from?.name ?? null;
  const due = beThere(leg);
  // Where nothing is advised, being there is the departure as it now stands.
  const advice: Pick<Next, 'beThere' | 'source' | 'says'> =
    due && due.source !== 'departure' ? due : { beThere: departs, source: 'departure', says: null };
  const g = GATES.find(
    (x) =>
      x.provider === leg.provider &&
      x.zone === leg.starts.zone &&
      (!x.fare || x.fare.test(leg.ticket ?? '')),
  );
  const gates = g ? new Date(booked.getTime() - g.minutes * 60_000) : null;
  const here = at(leg.from?.geo, fix);
  // A passed deadline gives way to the next: never "be there 12 minutes ago";
  // and once you are there, being there is done.
  const deadlines: [Stage, Date | null][] = [
    ['arrive', advice.source === 'departure' || here ? null : advice.beThere],
    ['gates', gates],
    ['departs', departs],
  ];
  for (const [stage, when] of deadlines) {
    if (when && when.getTime() > now.getTime()) return { leg, stage, at: when, station, here, ...advice };
  }
  // The leg was chosen for departing after now, so its departure is ahead.
  return { leg, stage: 'departs', at: departs, station, here, ...advice };
}

/** The leg under way: left, not yet arrived. */
export interface Ride {
  leg: Leg;
  /** When it arrives, as expected. */
  arrives: Date;
  station: string | null;
  /** The platform it arrives at, when known. */
  track: string | null;
  /** The next train after it, if it leaves within a day, and whether the
   *  change fits. */
  then: Connection | null;
}

const DAY_MS = 24 * 3_600_000;

/**
 * The leg you are on now, by its expected times: the card is about this ride
 * until it arrives, and only then about what is next.
 */
export function riding(legs: Leg[], now: Date): Ride | null {
  const t = now.getTime();
  for (const leg of legs) {
    const [leaves, arrives] = [leavesAt(leg), arrivesAt(leg)];
    if (!leaves || !arrives || isCancelled(leg)) continue;
    if (Date.parse(leaves) <= t && t < Date.parse(arrives)) {
      const onward = legs.find((l) => {
        const t2 = leavesAt(l);
        return l !== leg && !isCancelled(l) && t2 && Date.parse(t2) >= Date.parse(arrives) &&
          Date.parse(t2) - Date.parse(arrives) < DAY_MS;
      });
      return {
        leg,
        arrives: new Date(Date.parse(arrives)),
        station: leg.to?.name ?? null,
        track: leg.status?.arrival?.track ?? null,
        then: onward ? connection(leg, onward) : null,
      };
    }
  }
  return null;
}

/** "in 14 h 25", "in 25 min", "now"; past two days, "in 5 days". */
export function until(when: Date, now: Date): string {
  const minutes = Math.round((when.getTime() - now.getTime()) / 60_000);
  if (minutes <= 0) return 'now';
  if (minutes >= 48 * 60) return `in ${Math.floor(minutes / (24 * 60))} days`;
  return `in ${duration(minutes)}`;
}
