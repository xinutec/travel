import { Call, Leg, When } from './models';

const DAY = new Intl.DateTimeFormat('en-GB', {
  weekday: 'short',
  day: 'numeric',
  month: 'short',
  timeZone: 'UTC',
});
const CLOCK = new Intl.DateTimeFormat('en-GB', {
  hour: '2-digit',
  minute: '2-digit',
  timeZone: 'UTC',
});

/** A wall time's digits as a Date whose UTC fields ARE those digits, so
 *  formatting in UTC prints them back unchanged in any reader's zone. */
function wall(local: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})(?:T(\d{2}):(\d{2}))?$/.exec(local);
  if (!m) return null;
  return new Date(Date.UTC(+m[1], +m[2] - 1, +m[3], +(m[4] ?? 0), +(m[5] ?? 0)));
}

/** "Paris" from "Europe/Paris". */
export function city(zone: string): string {
  return (zone.split('/').pop() ?? zone).replaceAll('_', ' ');
}

/**
 * The day a moment falls on, as the document wrote it: "Thu 3 Dec". A UTC
 * instant with no wall time is dated in UTC, which is what is known.
 */
export function dayOf(w: When): string {
  const d = w.local ? wall(w.local) : w.utc ? new Date(w.utc) : null;
  return d ? DAY.format(d) : '';
}

/**
 * The clock time as the document wrote it, never moved into a zone it did not
 * name: "15:55 Paris time", "12:08" (no zone given), "11:08 UTC" (an instant
 * only). A date without a time gives "".
 */
export function clockOf(w: When): string {
  if (w.local) {
    if (!w.local.includes('T')) return '';
    const d = wall(w.local);
    if (!d) return '';
    return w.zone ? `${CLOCK.format(d)} ${city(w.zone)} time` : CLOCK.format(d);
  }
  if (w.utc) return `${CLOCK.format(new Date(w.utc))} UTC`;
  return '';
}

/** When a call happens as things stand: expected when predicted, else timetabled. */
function actual(call: Call | null | undefined): string | null {
  return call ? (call.expected ?? call.scheduled) : null;
}

/**
 * When the leg leaves, as an instant: the live status's expected departure
 * when there is one, else the booked instant. Everything that counts down
 * reads this, so a late train is neither past nor gone.
 */
export function leavesAt(leg: Leg): string | null {
  return actual(leg.status?.departure) ?? leg.starts.utc;
}

/** When the leg arrives, as [`leavesAt`] does for leaving. */
export function arrivesAt(leg: Leg): string | null {
  return actual(leg.status?.arrival) ?? leg.ends.utc;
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

/** How late a call runs, in whole minutes; `null` without a prediction. */
export function minutesLate(call: Call | null | undefined): number | null {
  if (!call?.expected) return null;
  return Math.round((Date.parse(call.expected) - Date.parse(call.scheduled)) / 60_000);
}

/** An instant's clock time in a zone (the reader's when none is named). */
export function clockIn(utc: string, zone: string | null): string {
  return new Intl.DateTimeFormat('en-GB', {
    hour: '2-digit',
    minute: '2-digit',
    ...(zone ? { timeZone: zone } : {}),
  }).format(new Date(utc));
}

/** The latest moment the leg is known to touch, for past/upcoming. */
function lastMoment(leg: Leg): { utc: string | null; local: string | null } {
  const end = leg.ends.utc || leg.ends.local ? leg.ends : leg.starts;
  return { utc: arrivesAt(leg) ?? (end === leg.starts ? leavesAt(leg) : null), local: end.local };
}

/**
 * Over once its end has passed. A wall time without a zone is compared as a
 * date only, a day late at worst: a leg stays "upcoming" until the day after.
 */
export function isPast(leg: Leg, now: Date): boolean {
  const { utc, local } = lastMoment(leg);
  if (utc) return new Date(utc).getTime() < now.getTime();
  if (local) {
    // The reader's calendar day, from local fields.
    const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
    return local.slice(0, 10) < today;
  }
  return false;
}

/** The group a leg is listed under: its starting day. */
export function dayKey(leg: Leg): string {
  return leg.starts.local?.slice(0, 10) ?? leg.starts.utc?.slice(0, 10) ?? '';
}
