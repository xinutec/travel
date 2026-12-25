import { lineColour, rideColour } from './colour';
import { Commute, Leave } from './models';
import { placeName } from './names';
import { Ride } from './timeline';
import { clockAt, clockIn } from './when';

/** One stretch of a way, drawn left to right. */
export interface Stretch {
  kind: 'ride' | 'walk';
  colour: string | null;
  minutes: number;
  /** What stands under its start: "08:41", "Metropolitan". */
  at: string;
  name: string;
  /** How much of it is behind you, 0 to 1. */
  done: number;
}

/** A way from here to there as one line, and what stands under its end. */
export interface Track {
  stretches: Stretch[];
  at: string;
  name: string;
}

/** Tubes run on London's clock, wherever the reader's is. */
export const LONDON = 'Europe/London';

const minutes = (from: string | Date, to: string | Date): number =>
  Math.max(1, Math.round((new Date(to).getTime() - new Date(from).getTime()) / 60_000));

/** The commute's first way: the walk while it is ahead, then the train. */
export function commuteTrack(c: Commute, now: Date): Track | null {
  const first = c.catches.at(0);
  if (!first) return null;
  const change = first.changes ? `, ${first.changes} ${first.changes === 1 ? 'change' : 'changes'}` : '';
  const total = minutes(first.departs, first.arrives);
  const walk = Math.round(c.walk.p80_min);
  const train: Stretch = {
    kind: 'ride',
    colour: lineColour(first.line),
    minutes: total,
    at: clockIn(first.departs, LONDON),
    name: `${first.line}${change}`,
    done: c.phase === 'aboard' ? Math.min(1, minutes(first.departs, now) / total) : 0,
  };
  const foot: Stretch = {
    kind: 'walk',
    colour: null,
    minutes: walk,
    // One word to the layout: it is not to be broken in two.
    at: `${c.walk.source === 'planner' ? '~' : ''}${walk}\u00a0min`,
    name: 'walk',
    done: 0,
  };
  return {
    stretches: c.phase === 'start' ? [foot, train] : [train],
    at: clockIn(first.arrives, LONDON),
    name: c.bound,
  };
}

/** The ride under way, from town to town. */
export function rideTrack(ride: Ride, reader: string): Track {
  const { leg } = ride;
  const from = clockAt(leg.starts, leg.status?.departure, reader);
  const platform = leg.status?.arrival?.track;
  return {
    stretches: [
      {
        kind: 'ride',
        colour: rideColour(leg),
        minutes: minutes(ride.left, ride.arrives),
        at: leg.from?.town ?? placeName(leg.from),
        name: `left\u00a0${from.time}`,
        done: ride.done,
      },
    ],
    at: placeName(leg.to),
    name: platform ? `platform ${platform}` : '',
  };
}

/** The way home after the last train. */
export function homeTrack(way: Leave, zone: string): Track | null {
  if (!way.arrives) return null;
  const at = (t: string) => clockIn(t, zone);
  const end = { at: at(way.arrives), name: 'home' };
  if (!way.ride) {
    return {
      stretches: [
        { kind: 'walk', colour: null, minutes: minutes(way.at, way.arrives), at: at(way.at), name: 'on foot', done: 0 },
      ],
      ...end,
    };
  }
  return {
    stretches: [
      { kind: 'walk', colour: null, minutes: minutes(way.at, way.ride.at), at: at(way.at), name: 'walk', done: 0 },
      {
        kind: 'ride',
        colour: lineColour(way.ride.line),
        minutes: minutes(way.ride.at, way.arrives),
        at: at(way.ride.at),
        name: [way.ride.line, ...way.then].join(', then '),
        done: 0,
      },
    ],
    ...end,
  };
}
