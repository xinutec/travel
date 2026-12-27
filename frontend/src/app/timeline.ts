import { Geo, Leg, Place, Source } from './models';
import { arrivesAt, isCancelled, leavesAt } from './when';

/** "1 h 04", "45 min". */
export function duration(minutes: number): string {
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h ? `${h} h ${String(m).padStart(2, '0')}` : `${m} min`;
}

/** "in 14 h 25", "in 25 min", "now"; past two days, "in 5 days". */
export function until(when: Date, now: Date): string {
  const minutes = Math.round((when.getTime() - now.getTime()) / 60_000);
  if (minutes <= 0) return 'now';
  if (minutes >= 48 * 60) return `in ${Math.floor(minutes / (24 * 60))} days`;
  return `in ${duration(minutes)}`;
}

/** Going somewhere, rather than being there. */
export function isRide(leg: Leg): boolean {
  return leg.kind === 'train' || leg.kind === 'bus' || leg.kind === 'flight';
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

/** From this long before a train, being at its station is being there for it
 *  (`leave::here`). */
const FOR_IT_MS = 3 * 3_600_000;

/** Whether a fix puts the phone at a place. Unknown counts as not there. */
export function at(place: Geo | null | undefined, fix: Fix | null): boolean {
  if (!place || !fix || fix.accuracy > USEFUL_FIX_M) return false;
  return metres(place, fix) <= Math.max(AT_STATION_M, fix.accuracy);
}

/** The server saw the owner at `leg`'s station (`leave::here`), and its
 *  answer still stands: a copy kept offline ages out by the server's own
 *  `here_until`. */
function serverSaysHere(leg: Leg, now: Date): boolean {
  return !!leg.here_until && now.getTime() < Date.parse(leg.here_until);
}

/** The deadlines of one departure, in order; the first still ahead is told. */
export type Stage = 'arrive' | 'gates' | 'departs';

export interface Next {
  leg: Leg;
  /** Which deadline is next. */
  stage: Stage;
  /** That deadline. */
  at: Date;
  /** When to be at the station; the departure where nothing is advised. */
  beThere: Date;
  source: Source;
  /** The reader is where it leaves from. */
  here: boolean;
}

/**
 * The first ride or event still ahead, with when to be there. It leaves at its
 * expected time; being there and the gates stay on the booked one, as a delay
 * can shrink again.
 */
export function next(legs: Leg[], now: Date, fix: Fix | null = null): Next | null {
  for (const leg of legs) {
    const leaves = leavesAt(leg);
    if (!leaves || Date.parse(leaves) <= now.getTime()) continue;
    if (isCancelled(leg) || !(isRide(leg) || leg.kind === 'event')) continue;
    const departs = new Date(leaves);
    const source = leg.be_there?.source ?? 'departure';
    const beThere = leg.be_there && source !== 'departure' ? new Date(leg.be_there.utc) : departs;
    const near = departs.getTime() - now.getTime() <= FOR_IT_MS;
    const here = serverSaysHere(leg, now) || (near && at(leg.from?.geo, fix));
    // A passed deadline gives way to the next: never "be there 12 minutes ago";
    // and once you are there, being there is done.
    const deadlines: [Stage, Date | null][] = [
      ['arrive', source === 'departure' || here ? null : beThere],
      ['gates', leg.be_there?.gates ? new Date(leg.be_there.gates) : null],
      ['departs', departs],
    ];
    const [stage, when] = deadlines.find(([, d]) => d && d > now) ?? ['departs', departs];
    return { leg, stage, at: when ?? departs, beThere, source, here };
  }
  return null;
}

/** Whether one place is the other. */
export function samePlace(a: Place | null | undefined, b: Place | null | undefined): boolean {
  return !!a && a.name.toLowerCase() === b?.name.toLowerCase();
}

/** The ride `leg` changes to, when the server says how that fits
 *  (`change.rs`): the next one still going. */
export function onwardOf(leg: Leg, legs: Leg[]): Leg | null {
  const rides = legs.filter((l) => isRide(l) && !isCancelled(l));
  const onward = rides.includes(leg) ? rides.at(rides.indexOf(leg) + 1) : null;
  return onward && onward.spare !== null ? onward : null;
}

/** The leg under way: left, not yet arrived. */
export interface Ride {
  leg: Leg;
  left: Date;
  /** When it arrives, as expected. */
  arrives: Date;
  /** How much of it is behind you, 0 to 1. */
  done: number;
  /** The ride it changes to, when one follows. */
  then: Leg | null;
}

/** The ride you are on now, by its expected times. */
export function riding(legs: Leg[], now: Date): Ride | null {
  for (const leg of legs) {
    const [leaves, arrives] = [leavesAt(leg), arrivesAt(leg)];
    if (!isRide(leg) || !leaves || !arrives || isCancelled(leg)) continue;
    const [from, to, t] = [Date.parse(leaves), Date.parse(arrives), now.getTime()];
    if (from > t || t >= to) continue;
    return {
      leg,
      left: new Date(from),
      arrives: new Date(to),
      done: (t - from) / (to - from),
      then: onwardOf(leg, legs),
    };
  }
  return null;
}
