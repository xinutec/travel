import { Leg } from './models';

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
}

export interface Strip {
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
  const placed = legs.filter((l) => l.starts.utc && l.ends.utc);
  if (!placed.length) return null;
  const first = new Date(placed[0].starts.utc!);
  const day = new Date(first.getFullYear(), first.getMonth(), first.getDate());
  const segments = placed.map((leg) => ({
    leg,
    from: hourOf(leg.starts.utc!, day),
    to: hourOf(leg.ends.utc!, day),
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
    });
  }
  // At least 07–21, widened to whole hours around what is placed.
  const start = Math.min(7, Math.floor(Math.min(...segments.map((s) => s.from))));
  const end = Math.max(21, Math.ceil(Math.max(...segments.map((s) => s.to))));
  return { start, end, segments, changes };
}

/** "1 h 04", "45 min". */
export function duration(minutes: number): string {
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h ? `${h} h ${String(m).padStart(2, '0')}` : `${m} min`;
}

/**
 * How early an operator asks you to be there, in minutes, where it says so.
 * Eurostar: its own "essential info" email asked for 10:16 for an 11:31
 * departure (and its gates close 30 minutes before).
 */
const EARLY: Record<string, number> = { Eurostar: 75 };

export interface Next {
  leg: Leg;
  /** The instant to be at the station: its departure, less the operator's ask. */
  beThere: Date;
  /** The operator asked for it; otherwise `beThere` is the departure. */
  early: boolean;
  station: string | null;
}

/** The first leg that has not left yet, with when to be there. */
export function next(legs: Leg[], now: Date): Next | null {
  const leg = legs.find((l) => l.starts.utc && Date.parse(l.starts.utc) > now.getTime() && !l.cancelled);
  if (!leg?.starts.utc) return null;
  const ask = EARLY[leg.provider ?? ''] ?? 0;
  return {
    leg,
    beThere: new Date(Date.parse(leg.starts.utc) - ask * 60_000),
    early: ask > 0,
    station: leg.from?.name ?? null,
  };
}

/** "in 14 h 25", "in 25 min", "now"; past two days, "in 5 days". */
export function until(when: Date, now: Date): string {
  const minutes = Math.round((when.getTime() - now.getTime()) / 60_000);
  if (minutes <= 0) return 'now';
  if (minutes >= 48 * 60) return `in ${Math.floor(minutes / (24 * 60))} days`;
  return `in ${duration(minutes)}`;
}
