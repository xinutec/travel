import { describe, expect, it } from 'vitest';

import { Leg, When } from './models';
import { duration, next, strip, until } from './timeline';

const w = (p: Partial<When>): When => ({ local: null, zone: null, utc: null, ...p });

function leg(p: Partial<Leg>): Leg {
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
    cancelled: false,
    messages: [],
    ...p,
  };
}

// Thursday's two trains, as instants.
const eurostar = leg({
  provider: 'Eurostar',
  from: { name: 'London St Pancras Int’l', country: 'GB' },
  to: { name: 'Paris Gare du Nord', country: 'FR' },
  starts: w({ utc: '2030-03-07T11:31:00Z' }),
  ends: w({ utc: '2030-03-07T13:51:00Z' }),
});
const tgv = leg({
  name: 'TGV 9999',
  from: { name: 'Paris Est', country: 'FR' },
  to: { name: 'Karlsruhe Hbf', country: 'DE' },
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
    const same = { ...tgv, from: { name: 'Paris Gare du Nord', country: 'FR' } };
    expect(strip([eurostar, same])!.changes[0].walk).toBeNull();
  });
});

describe('next', () => {
  it('is the first leg not yet gone, with the operator’s ask before it', () => {
    const n = next([eurostar, tgv], new Date('2030-03-06T20:00:00Z'))!;
    expect(n.leg).toBe(eurostar);
    expect(n.early).toBe(true);
    expect(n.beThere.toISOString()).toBe('2030-03-07T10:16:00.000Z');
    expect(n.station).toBe('London St Pancras Int’l');
  });

  it('asks nothing extra where the operator says nothing', () => {
    const n = next([eurostar, tgv], new Date('2030-03-07T12:00:00Z'))!;
    expect(n.leg).toBe(tgv);
    expect(n.early).toBe(false);
    expect(n.beThere.toISOString()).toBe('2030-03-07T14:55:00.000Z');
  });

  it('skips a cancelled leg and is nothing once all have left', () => {
    expect(next([{ ...eurostar, cancelled: true }, tgv], new Date('2030-03-06T20:00:00Z'))!.leg).toBe(tgv);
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
