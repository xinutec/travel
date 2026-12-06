import { describe, expect, it } from 'vitest';

import { Leg, When } from './models';
import { at, connection, duration, elapsed, fits, metres, next, riding, strip, until } from './timeline';

const w = (p: Partial<When>): When => ({ local: null, zone: null, utc: null, ...p });

/** When to be at the station, as `be_there.rs` sends it. The rule itself is
 *  tested there; here a leg carries its outcome. */
const rule = (utc: string, says: string, gates: string | null = null) => ({
  utc,
  source: 'rule' as const,
  says,
  gates,
});
const advice = (utc: string, gates: string | null = null) => ({
  utc,
  source: 'operator' as const,
  says: null,
  gates,
});

function leg(p: Partial<Leg>): Leg {
  const utc = p.starts?.utc;
  return {
    kind: 'train',
    reference: null,
    provider: null,
    name: null,
    from: null,
    to: null,
    starts: w({}),
    ends: w({}),
    seat: null,
    ticket: null,
    tickets: [],
    cancelled: false,
    arrive_by: w({}),
    // Nothing advised: the server's answer is the departure.
    be_there: utc ? { utc, source: 'departure', says: null, gates: null } : null,
    leave: null,
    here_until: null,
    walk: null,
    home_way: null,
    messages: [],
    status: null,
    ...p,
  };
}

const ST_PANCRAS = { lat: 51.53, lon: -0.12528 };

// Thursday's two trains, as instants.
const eurostar = leg({
  provider: 'Eurostar',
  from: { name: 'London St Pancras Int’l', country: 'GB', geo: ST_PANCRAS },
  to: { name: 'Paris Gare du Nord', country: 'FR', geo: null },
  starts: w({ local: '2030-03-07T11:31', zone: 'Europe/London', utc: '2030-03-07T11:31:00Z' }),
  ends: w({ utc: '2030-03-07T13:51:00Z' }),
  be_there: rule('2030-03-07T10:16:00Z', 'Eurostar’s usual from London', '2030-03-07T11:01:00Z'),
});
const tgv = leg({
  name: 'TGV 9999',
  from: { name: 'Paris Est', country: 'FR', geo: null },
  to: { name: 'Karlsruhe Hbf', country: 'DE', geo: null },
  starts: w({ utc: '2030-03-07T14:55:00Z' }),
  ends: w({ utc: '2030-03-07T17:34:00Z' }),
});

describe('strip', () => {
  it('measures the change between two legs and names the station walk', () => {
    const s = strip([eurostar, tgv])!;
    expect(s.segments.map((x) => x.label)).toEqual(['Eurostar', 'TGV 9999']);
    expect(s.changes).toHaveLength(1);
    expect(s.changes[0].minutes).toBe(64);
    expect(s.changes[0].walk).toBe('Paris Gare du Nord → Paris Est');
    expect(s.segments[1].to - s.segments[0].from).toBeCloseTo(6.05, 2);
  });

  it('spans at least 07–21 and widens to what it holds', () => {
    const s = strip([eurostar, tgv])!;
    expect(s.end - s.start).toBeGreaterThanOrEqual(14);
    const late = leg({ starts: w({ utc: '2030-03-07T21:30:00Z' }), ends: w({ utc: '2030-03-07T23:10:00Z' }) });
    const t = strip([late])!;
    expect(t.end).toBeGreaterThanOrEqual(t.segments[0].to);
  });

  it('leaves out a leg without an instant, and is nothing when none has one', () => {
    const wall = leg({ starts: w({ local: '2030-03-07T12:08' }), ends: w({ local: '2030-03-07T14:51' }) });
    expect(strip([wall])).toBeNull();
    expect(strip([wall, eurostar])!.segments).toHaveLength(1);
  });

  it('names no walk when the change is at one station', () => {
    const same = { ...tgv, from: { name: 'Paris Gare du Nord', country: 'FR', geo: null } };
    expect(strip([eurostar, same])!.changes[0].walk).toBeNull();
  });
});

describe('now on the strip', () => {
  // Built from the strip's own day, so the test holds in any zone it runs in.
  const s = strip([eurostar, tgv])!;
  const later = (hours: number) => new Date(s.day.getTime() + hours * 3_600_000);

  it('is where now falls, on today’s strip only', () => {
    expect(elapsed(s, later(12.5))).toBeCloseTo(12.5, 5);
    expect(elapsed(s, later(36))).toBeNull();
    expect(elapsed(s, later(-12))).toBeNull();
  });

  it('stays on the bar before it starts and after it ends', () => {
    expect(elapsed(s, later(1))).toBe(s.start);
    expect(elapsed(s, later(23.5))).toBe(s.end);
  });
});

describe('next', () => {
  const evening = new Date('2030-03-06T20:00:00Z');

  it('takes the operator’s own advice for the trip first', () => {
    const advised = { ...eurostar, be_there: advice('2030-03-07T10:20:00Z', '2030-03-07T11:01:00Z') };
    const n = next([advised, tgv], evening)!;
    expect(n.source).toBe('operator');
    expect(n.beThere.toISOString()).toBe('2030-03-07T10:20:00.000Z');
    expect(n.station).toBe('London St Pancras Int’l');
  });

  it('falls back to the operator’s general rule, and says so', () => {
    const n = next([eurostar, tgv], evening)!;
    expect(n.source).toBe('rule');
    expect(n.beThere.toISOString()).toBe('2030-03-07T10:16:00.000Z');
    expect(n.says).toBe('Eurostar’s usual from London');
  });

  it('is the departure itself where nothing is known', () => {
    const n = next([eurostar, tgv], new Date('2030-03-07T12:00:00Z'))!;
    expect(n.leg).toBe(tgv);
    expect(n.source).toBe('departure');
    expect(n.beThere.toISOString()).toBe('2030-03-07T14:55:00.000Z');
  });

  it('moves on to the gates, then the departure, once a deadline has passed', () => {
    const advised = { ...eurostar, be_there: advice('2030-03-07T10:16:00Z', '2030-03-07T11:01:00Z') };
    const at = (t: string) => next([advised], new Date(t))!;
    expect(at('2030-03-07T10:00:00Z').stage).toBe('arrive');
    const gates = at('2030-03-07T10:28:00Z');
    expect(gates.stage).toBe('gates');
    expect(gates.at.toISOString()).toBe('2030-03-07T11:01:00.000Z');
    const departs = at('2030-03-07T11:10:00Z');
    expect(departs.stage).toBe('departs');
    expect(departs.at.toISOString()).toBe('2030-03-07T11:31:00.000Z');
  });

  it('goes straight to the departure where no gate time is known', () => {
    const n = next([tgv], new Date('2030-03-07T14:00:00Z'))!;
    expect(n.stage).toBe('departs');
    expect(n.at.toISOString()).toBe('2030-03-07T14:55:00.000Z');
  });

  it('skips a cancelled leg and is nothing once all have left', () => {
    expect(next([{ ...eurostar, cancelled: true }, tgv], evening)!.leg).toBe(tgv);
    expect(next([eurostar, tgv], new Date('2030-03-08T00:00:00Z'))).toBeNull();
  });
});

describe('wording', () => {
  it('says durations and countdowns plainly', () => {
    expect(duration(64)).toBe('1 h 04');
    expect(duration(45)).toBe('45 min');
    const now = new Date('2030-03-06T20:00:00Z');
    expect(until(new Date('2030-03-07T10:25:00Z'), now)).toBe('in 14 h 25');
    expect(until(new Date('2030-03-06T20:25:00Z'), now)).toBe('in 25 min');
    expect(until(now, now)).toBe('now');
    expect(until(new Date('2030-03-08T19:59:00Z'), now)).toBe('in 47 h 59');
    expect(until(new Date('2030-03-11T21:00:00Z'), now)).toBe('in 5 days');
  });
});

describe('at the station', () => {
  // Before the 10:16 "be there by", so only being there can skip it.
  const evening = new Date('2030-03-07T10:00:00Z');
  const fix = (lat: number, lon: number, accuracy = 20) => ({ lat, lon, accuracy });

  it('measures distance on the Earth', () => {
    // St Pancras to Paris Gare du Nord is about 343 km.
    expect(metres(ST_PANCRAS, { lat: 48.88111, lon: 2.35528 }) / 1000).toBeCloseTo(343, -1);
  });

  it('counts a fix in the station, and not one across town', () => {
    expect(at(ST_PANCRAS, fix(51.5312, -0.1262))).toBe(true);
    expect(at(ST_PANCRAS, fix(51.5007, -0.1246))).toBe(false); // Westminster
  });

  it('treats a vague fix, or a station without a place, as not knowing', () => {
    expect(at(ST_PANCRAS, fix(51.53, -0.12528, 5_000))).toBe(false);
    expect(at(null, fix(51.53, -0.12528))).toBe(false);
    expect(at(ST_PANCRAS, null)).toBe(false);
  });

  it('skips "be there by" once you are there, and says where you are', () => {
    const away = next([eurostar, tgv], evening, null)!;
    expect(away.stage).toBe('arrive');
    expect(away.here).toBe(false);
    const there = next([eurostar, tgv], evening, fix(51.5312, -0.1262))!;
    expect(there.here).toBe(true);
    expect(there.stage).toBe('gates');
    expect(there.at.toISOString()).toBe('2030-03-07T11:01:00.000Z');
  });
});

describe('a train running late', () => {
  // The TGV 45 minutes late out of Paris and an hour late into Karlsruhe, as
  // a live status said it.
  const late = leg({
    ...tgv,
    status: {
      source: 'Transitous',
      checked_at: '2030-03-07T14:30:00Z',
      departure: {
        scheduled: '2030-03-07T14:55:00Z',
        expected: '2030-03-07T15:40:00Z',
        track: null,
        scheduled_track: null,
        cancelled: false,
      },
      arrival: {
        scheduled: '2030-03-07T17:34:00Z',
        expected: '2030-03-07T18:34:00Z',
        track: '10',
        scheduled_track: '9',
        cancelled: false,
      },
      cancelled: false,
      real_time: true,
    },
  });

  it('counts down to the expected departure, not the booked one', () => {
    const n = next([eurostar, late], new Date('2030-03-07T15:00:00Z'))!;
    expect(n.leg).toBe(late);
    expect(n.at.toISOString()).toBe('2030-03-07T15:40:00.000Z');
  });

  it('keeps the advice to be there on the booked time: a delay can shrink', () => {
    const advised = {
      ...eurostar,
      be_there: advice('2030-03-07T10:16:00Z', '2030-03-07T11:01:00Z'),
      status: { ...late.status!, departure: { ...late.status!.departure!, scheduled: '2030-03-07T11:31:00Z', expected: '2030-03-07T12:31:00Z' } },
    };
    const n = next([advised], new Date('2030-03-07T10:00:00Z'))!;
    expect(n.stage).toBe('arrive');
    expect(n.beThere.toISOString()).toBe('2030-03-07T10:16:00.000Z');
  });

  it('sits on the strip where it will run, and the change follows it', () => {
    const s = strip([eurostar, late])!;
    expect(s.changes[0].minutes).toBe(64 + 45);
    expect(s.segments[1].to - s.segments[1].from).toBeCloseTo(2 + 54 / 60, 2);
  });

  it('is no next train once cancelled by the operator', () => {
    const gone = { ...late, status: { ...late.status!, cancelled: true } };
    expect(next([gone], new Date('2030-03-07T14:00:00Z'))).toBeNull();
  });
});

describe('on board', () => {
  it('is the leg under way, until it arrives', () => {
    const r = riding([eurostar, tgv], new Date('2030-03-07T15:30:00Z'))!;
    expect(r.leg).toBe(tgv);
    expect(r.arrives.toISOString()).toBe('2030-03-07T17:34:00.000Z');
    expect(r.station).toBe('Karlsruhe Hbf');
    expect(riding([eurostar, tgv], new Date('2030-03-07T14:00:00Z'))).toBeNull();
    expect(riding([eurostar, tgv], new Date('2030-03-07T17:34:00Z'))).toBeNull();
  });

  it('runs by the expected times, platform included', () => {
    const late = {
      ...tgv,
      status: {
        source: 'Transitous',
        checked_at: '2030-03-07T17:00:00Z',
        departure: null,
        arrival: {
          scheduled: '2030-03-07T17:34:00Z',
          expected: '2030-03-07T18:09:00Z',
          track: '10',
          scheduled_track: null,
          cancelled: false,
        },
        cancelled: false,
        real_time: true,
      },
    };
    const r = riding([late], new Date('2030-03-07T17:50:00Z'))!;
    expect(r.arrives.toISOString()).toBe('2030-03-07T18:09:00.000Z');
    expect(r.track).toBe('10');
  });
});

describe('a change between trains', () => {
  // Sunday's shape: an ICE into Paris Est, then the Eurostar from Nord.
  const EST = { lat: 48.8768, lon: 2.3591 };
  const NORD = { lat: 48.8809, lon: 2.3553 };
  const ice = leg({
    name: 'ICE 9998',
    from: { name: 'Karlsruhe Hbf', country: 'DE', geo: null },
    to: { name: 'Paris Est', country: 'FR', geo: EST },
    starts: w({ utc: '2030-03-10T11:08:00Z' }),
    ends: w({ utc: '2030-03-10T13:51:00Z' }),
  });
  const home = leg({
    provider: 'Eurostar',
    from: { name: 'Paris Gare du Nord', country: 'FR', geo: NORD },
    to: { name: 'London St Pancras Int’l', country: 'GB', geo: ST_PANCRAS },
    starts: w({ local: '2030-03-10T17:06', zone: 'Europe/Paris', utc: '2030-03-10T16:06:00Z' }),
    ends: w({ utc: '2030-03-10T17:39:00Z' }),
    be_there: rule('2030-03-10T15:06:00Z', 'Eurostar’s usual from Paris'),
  });
  const late = (expected: string) => ({
    ...ice,
    status: {
      source: 'Transitous',
      checked_at: '2030-03-10T12:00:00Z',
      departure: null,
      arrival: { scheduled: '2030-03-10T13:51:00Z', expected, track: null, scheduled_track: null, cancelled: false },
      cancelled: false,
      real_time: true,
    },
  });

  it('fits the walk and the next train’s check-in, by its operator’s rule', () => {
    const c = connection(ice, home)!;
    expect(c.source).toBe('rule');
    expect(c.deadline.toISOString()).toBe('2030-03-10T15:06:00.000Z');
    expect(c.walk).toBe(9); // Est to Nord, about 530 m as the crow flies
    expect(c.spare).toBe(75 - 9);
  });

  it('is too short once the first train runs late enough', () => {
    expect(connection(late('2030-03-10T15:00:00Z'), home)!.spare).toBe(6 - 9);
  });

  it('takes the operator’s own advice for the trip over its rule', () => {
    const advised = { ...home, be_there: advice('2030-03-10T15:21:00Z') };
    const c = connection(ice, advised)!;
    expect(c.source).toBe('operator');
    expect(c.spare).toBe(90 - 9);
  });

  it('takes the walk the server routed over the straight-line guess, and says it plainly', () => {
    const walked = { ...home, walk: { from: 'Paris Est', minutes: 11, metres: 734, via: [], stairs: false, line: [] } };
    const c = connection(ice, walked)!;
    expect(c.walk).toBe(11);
    expect(c.routed).toBe(true);
    expect(c.spare).toBe(75 - 11);
    expect(fits(c)).toMatch(/after a 11 min walk$/);
    expect(fits(connection(ice, home)!)).toMatch(/after a ~9 min walk$/);
  });

  it('walks nowhere at one station, and counts to the departure where nothing is asked', () => {
    const onward = leg({
      name: 'TGV 9999',
      from: { name: 'Paris Est', country: 'FR', geo: EST },
      starts: w({ utc: '2030-03-10T14:55:00Z' }),
      ends: w({ utc: '2030-03-10T17:00:00Z' }),
    });
    const c = connection(ice, onward)!;
    expect(c.walk).toBeNull();
    expect(c.source).toBe('departure');
    expect(c.spare).toBe(64);
    // A delay can shrink again: the deadline is the booked departure, and says so.
    expect(fits(c)).toMatch(/· TGV 9999 is booked to leave at \d\d:\d\d$/);
  });

  it('says it in a sentence, in the onward station’s time', () => {
    expect(fits(connection(ice, home)!)).toBe(
      '1 h 06 to spare · at Paris Gare du Nord by 16:06 (Eurostar’s usual from Paris), after a ~9 min walk',
    );
    expect(fits(connection(late('2030-03-10T15:00:00Z'), home)!)).toMatch(/^3 min short · /);
  });

  it('follows you on board: the card says whether the next train is still made', () => {
    const r = riding([late('2030-03-10T15:00:00Z'), home], new Date('2030-03-10T14:30:00Z'))!;
    expect(r.then!.onward).toBe(home);
    expect(r.then!.spare).toBe(-3);
  });

  it('is on the strip with its change', () => {
    const s = strip([late('2030-03-10T15:00:00Z'), home])!;
    expect(s.changes[0].connection!.spare).toBe(-3);
  });
});
