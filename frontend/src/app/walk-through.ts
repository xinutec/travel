import { Moment, momentOf } from './moment';
import { Trip } from './trips';

/** One screen of a trip: the moment, seen at a time while it lasts, by the
 *  clock of where the traveller then is. */
export interface Step {
  at: Date;
  reader: string;
  moment: Moment;
}

const MIN_MS = 60_000;
/** Time is walked in steps this long: shorter than any screen lasts. */
const STRIDE_MS = 5 * MIN_MS;
/** From the evening before a trip begins, to the night after its last day. */
const BEFORE_MS = 5 * 60 * MIN_MS;
const AFTER_MS = 26 * 60 * MIN_MS;

/** The zone of the last place left or reached by `at`; `home` until then. */
function zoneAt(trip: Trip, at: number, home: string): string {
  let zone = home;
  for (const leg of trip.legs) {
    for (const end of [leg.starts, leg.ends]) {
      if (end.zone && end.utc && Date.parse(end.utc) <= at) zone = end.zone;
    }
  }
  return zone;
}

/** What names a screen: its place, and what it says. */
const screen = ({ title, answer }: Moment): string => `${title}|${answer?.say.toLowerCase().replace(/ (at|about)$/, '')}`;

/**
 * A trip's screens in the order they come, each at the middle of its time: how
 * a day will go, or went.
 */
export function stepsOf(trip: Trip, home: string): Step[] {
  const begins = Date.parse(`${trip.first}T00:00:00Z`) - BEFORE_MS;
  const ends = Date.parse(`${trip.last}T00:00:00Z`) + AFTER_MS;
  const seen = (t: number): Step => {
    const [at, reader] = [new Date(t), zoneAt(trip, t, home)];
    return { at, reader, moment: momentOf([trip], null, at, reader) };
  };

  const steps: Step[] = [];
  let since = begins;
  let now = seen(begins);
  for (let t = begins + STRIDE_MS; t <= ends + STRIDE_MS; t += STRIDE_MS) {
    const later = seen(t);
    if (t <= ends && screen(now.moment) === screen(later.moment)) continue;
    const middle = Math.floor((since + t - STRIDE_MS) / 2 / MIN_MS) * MIN_MS;
    if (now.moment.answer) steps.push(seen(middle));
    [since, now] = [t, later];
  }
  return steps;
}
