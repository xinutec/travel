import { Call, Leg, When } from './models';

const made = new Map<string, Intl.DateTimeFormat>();

/** `at` in words; each formatter is made once, which costs far more than its use. */
function format(at: Date, locale: string, options: Intl.DateTimeFormatOptions): string {
  const key = locale + JSON.stringify(options);
  const formatter = made.get(key) ?? new Intl.DateTimeFormat(locale, options);
  made.set(key, formatter);
  return formatter.format(at);
}

/** The zone of the reader's own clock. */
export function readerZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

/** "Paris" from "Europe/Paris". */
export function city(zone: string): string {
  return (zone.split('/').pop() ?? zone).replaceAll('_', ' ');
}

/** An instant's clock time in a zone: "15:55". */
export function clockIn(at: string | Date, zone: string): string {
  return format(new Date(at), 'en-GB', { hour: '2-digit', minute: '2-digit', timeZone: zone });
}

/** An instant's calendar day in a zone, as a day key: `YYYY-MM-DD`. */
export function dayIn(at: string | Date, zone: string): string {
  return format(new Date(at), 'en-CA', { year: 'numeric', month: '2-digit', day: '2-digit', timeZone: zone });
}

/** A day key as a Date whose UTC fields are that day's. */
function dateOf(day: string): Date {
  return new Date(`${day}T00:00:00Z`);
}

/** Whole days from one day key to another. */
export function daysFrom(a: string, b: string): number {
  return Math.round((dateOf(b).getTime() - dateOf(a).getTime()) / 86_400_000);
}

const formatted = (day: string, options: Intl.DateTimeFormatOptions): string =>
  format(dateOf(day), 'en-GB', { ...options, timeZone: 'UTC' });

/** "Friday". */
export function weekday(day: string): string {
  return formatted(day, { weekday: 'long' });
}

/** " 2026", for a day of another year than `today`'s that is not close by. */
function year(day: string, today: string): string {
  const close = Math.abs(daysFrom(today, day)) < 60;
  return close || day.slice(0, 4) === today.slice(0, 4) ? '' : ` ${day.slice(0, 4)}`;
}

/** "today", "tomorrow", "Friday" within the week, else "12 March". */
export function dayWord(day: string, today: string): string {
  const days = daysFrom(today, day);
  if (days === 0) return 'today';
  if (days === 1) return 'tomorrow';
  return days > 0 && days < 7 ? weekday(day) : formatted(day, { day: 'numeric', month: 'long' }) + year(day, today);
}

/** "Friday 12 March". */
export function longDay(day: string, today: string): string {
  return `${weekday(day)} ${formatted(day, { day: 'numeric', month: 'long' })}${year(day, today)}`;
}

/** From one day to another: "Friday to Sunday" within the week, "12–14 March",
 *  "30 September – 8 October"; one day alone as itself. */
export function span(first: string, last: string, today: string): string {
  const big = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
  if (first === last) return big(dayWord(first, today));
  const near = (d: string) => daysFrom(today, d) >= 0 && daysFrom(today, d) < 7;
  if (near(first) && near(last)) return `${big(dayWord(first, today))} to ${dayWord(last, today)}`;
  const month = (d: string) => formatted(d, { month: 'long' });
  const date = (d: string) => `${Number(d.slice(8))}`;
  return first.slice(0, 7) === last.slice(0, 7)
    ? `${date(first)}–${date(last)} ${month(last)}${year(last, today)}`
    : `${date(first)} ${month(first)} – ${date(last)} ${month(last)}${year(last, today)}`;
}

/** When a call happens as things stand: expected when predicted, else timetabled. */
function actual(call: Call | null | undefined): string | null {
  return call ? (call.expected ?? call.scheduled) : null;
}

/** When the leg leaves, as an instant: the live status's expected departure
 *  when there is one, else the booked one, so a late train is not gone. */
export function leavesAt(leg: Leg): string | null {
  return actual(leg.status?.departure) ?? leg.starts.utc;
}

/** When the leg arrives, as [`leavesAt`] does for leaving. */
export function arrivesAt(leg: Leg): string | null {
  return actual(leg.status?.arrival) ?? leg.ends.utc;
}

/** One end of a leg as a clock on the wall there shows it. */
export interface Clock {
  /** "15:55" as things stand; nothing when only the day is known. */
  time: string;
  /** Whose clock it is; `null` when the document did not say. */
  zone: string | null;
  /** The instant, when it is known. */
  at: string | null;
}

/**
 * A booked moment, moved by what its call now says. A wall time stays its
 * place's own: only an instant with no place is told by the reader's clock.
 */
export function clockAt(w: When, call: Call | null | undefined, reader: string): Clock {
  const wall = w.local?.slice(11, 16) ?? '';
  const at = actual(call) ?? w.utc;
  if (!at) return { time: wall, zone: wall ? w.zone : null, at };
  const zone = w.zone ?? (wall ? null : reader);
  if (zone) return { time: clockIn(at, zone), zone, at };
  // An offset but no zone: the wall time, moved as far as the instant is.
  const moved = Date.parse(at) - Date.parse(w.utc ?? call?.scheduled ?? at);
  return { time: clockIn(new Date(Date.parse(`${w.local}:00Z`) + moved), 'UTC'), zone, at };
}

/** Whether two zones' clocks read alike at an instant. */
export function sameClock(at: string, a: string, b: string): boolean {
  return a === b || clockIn(at, a) === clockIn(at, b);
}

/** Cancelled by the booking or by the operator's live data. */
export function isCancelled(leg: Leg): boolean {
  return leg.cancelled || !!leg.status?.cancelled;
}

/** The server looks a train up every 2 minutes from 3 hours before it
 *  leaves, hourly before that (`status/poll.rs`); a look-up several rounds
 *  old has stopped. */
const NEAR_MS = 3 * 3_600_000;
const STALE_NEAR_MS = 10 * 60_000;
const STALE_FAR_MS = 2 * 3_600_000;

/**
 * Whether a looked-up status has stopped being refreshed: the poller down,
 * the source failing, or the phone offline. An operator's email is dated by
 * itself and is never stale this way.
 */
export function isStale(leg: Leg, now: Date): boolean {
  const s = leg.status;
  if (s?.source !== 'Transitous') return false;
  const leaves = leg.starts.utc ?? s.departure?.scheduled;
  const near = !!leaves && Date.parse(leaves) - now.getTime() <= NEAR_MS;
  return now.getTime() - Date.parse(s.checked_at) > (near ? STALE_NEAR_MS : STALE_FAR_MS);
}

/** Fewer minutes than this off the timetable is on time. */
const LATE_MIN = 3;

/** How late a call runs, in whole minutes, when that is worth saying. */
export function late(call: Call | null | undefined): number | null {
  if (!call?.expected) return null;
  const minutes = Math.round((Date.parse(call.expected) - Date.parse(call.scheduled)) / 60_000);
  return minutes >= LATE_MIN ? minutes : null;
}

/** The day a moment falls on where it happens, as a day key; none known, "". */
export function dayKey(w: When, reader: string): string {
  return w.local?.slice(0, 10) ?? (w.utc ? dayIn(w.utc, reader) : '');
}

/**
 * Over once its end has passed. A wall time without a zone is compared as a
 * day only, a day late at worst.
 */
export function isPast(leg: Leg, now: Date, reader: string): boolean {
  const ends = leg.ends.utc ?? leg.ends.local;
  const at = arrivesAt(leg) ?? (ends ? null : leavesAt(leg));
  if (at) return Date.parse(at) < now.getTime();
  const day = dayKey(ends ? leg.ends : leg.starts, reader);
  return !!day && day < dayIn(now, reader);
}
