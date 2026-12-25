import { rideColour } from './colour';
import { Leg } from './models';
import { legName, placeName } from './names';
import { isRide, onwardOf } from './timeline';
import { arrivesAt, clockAt, clockIn, dayIn, dayKey, isCancelled, isPast, leavesAt } from './when';

/** A time away: its bookings in order, and the days it spans. */
export interface Trip {
  id: string;
  title: string;
  legs: Leg[];
  /** Day keys, each where it happens. */
  first: string;
  last: string;
}

/** The legs by the trip the server gave each, in the order they begin. */
export function tripsOf(legs: Leg[], reader: string): Trip[] {
  const trips = new Map<string, Trip>();
  for (const leg of legs) {
    if (!leg.trip) continue;
    const starts = dayKey(leg.starts, reader);
    const ends = dayKey(leg.ends, reader) || starts;
    const trip = trips.get(leg.trip.id);
    if (trip) {
      trip.legs.push(leg);
      if (starts < trip.first) trip.first = starts;
      if (ends > trip.last) trip.last = ends;
    } else {
      trips.set(leg.trip.id, { ...leg.trip, legs: [leg], first: starts, last: ends });
    }
  }
  return [...trips.values()].sort((a, b) => a.first.localeCompare(b.first));
}

/** Over from the day after it ends, once its last train has arrived too. */
export function isOver(trip: Trip, now: Date, reader: string): boolean {
  return trip.last < dayIn(now, reader) && trip.legs.every((l) => isPast(l, now, reader));
}

/** One stroke of a trip's small line: a ride in its colour, a change of
 *  trains, or the stay between journeys. */
export type Stroke = { kind: 'ride'; colour: string; minutes: number } | { kind: 'change' } | { kind: 'stay' };

/** What a ride of unknown length is drawn as. */
const USUAL_MIN = 120;

/** The trip as one small line; nothing for one without rides. */
export function strokes(trip: Trip): Stroke[] {
  if (!trip.legs.some(isRide)) return [];
  const line: Stroke[] = [];
  let before: Leg | null = null;
  for (const leg of trip.legs) {
    if (isCancelled(leg) || !(isRide(leg) || leg.kind === 'lodging')) continue;
    const last = line.at(-1)?.kind;
    if (!isRide(leg)) {
      if (last !== 'stay') line.push({ kind: 'stay' });
      continue;
    }
    if (last === 'ride' && before) line.push({ kind: onwardOf(before, trip.legs) === leg ? 'change' : 'stay' });
    const [leaves, arrives] = [leavesAt(leg), arrivesAt(leg)];
    const minutes = leaves && arrives ? (Date.parse(arrives) - Date.parse(leaves)) / 60_000 : USUAL_MIN;
    line.push({ kind: 'ride', colour: rideColour(leg), minutes });
    before = leg;
  }
  return line;
}

/** How a trip begins, in a line: "Be at London St Pancras by 09:01". */
export function beginning(trip: Trip, reader: string): string {
  const leg = trip.legs[0];
  const { time, zone } = clockAt(leg.starts, null, reader);
  if (isRide(leg)) {
    const from = placeName(leg.from);
    if (leg.be_there && leg.be_there.source !== 'departure') {
      return `Be at ${from} by ${clockIn(leg.be_there.utc, zone ?? reader)}`;
    }
    const name = legName(leg);
    if (time) return `${name} at ${time}${from ? ` from ${from}` : ''}`;
    return from && leg.to ? `${name}, ${from} to ${placeName(leg.to)}` : name;
  }
  if (leg.kind === 'lodging') return leg.name === trip.title ? '' : legName(leg);
  const where = placeName(leg.to);
  return [time, where === trip.title ? '' : where].filter(Boolean).join(', ');
}
