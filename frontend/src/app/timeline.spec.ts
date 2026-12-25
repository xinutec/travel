import { describe, expect, it } from 'vitest';

import { PARIS, ST_PANCRAS, TRIP, at as wall, call, eurostar, hotel, lateBy, leg, looked, tgv } from './testing/bookings';
import { at, connection, duration, metres, next, onwardOf, riding, until } from './timeline';

const on = (time: string) => new Date(`2030-03-08T${time}:00Z`);

describe('wording', () => {
  it('says durations and countdowns plainly', () => {
    expect([duration(64), duration(45)]).toEqual(['1 h 04', '45 min']);
    const now = new Date('2030-03-06T20:00:00Z');
    const says = (t: string) => until(new Date(t), now);
    expect(says('2030-03-07T10:25:00Z')).toBe('in 14 h 25');
    expect(says('2030-03-06T20:25:00Z')).toBe('in 25 min');
    expect(says('2030-03-06T20:00:00Z')).toBe('now');
    expect(says('2030-03-08T19:59:00Z')).toBe('in 47 h 59');
    expect(says('2030-03-11T21:00:00Z')).toBe('in 5 days');
  });
});

describe('what is next', () => {
  it('is to be at the station, then the gates, then the departure', () => {
    const told = (t: string) => {
      const n = next(TRIP, on(t))!;
      return [n.leg.name, n.stage, n.at.toISOString().slice(11, 16)];
    };
    expect(told('08:00')).toEqual(['Eurostar 9014', 'arrive', '09:01']);
    expect(told('09:01')).toEqual(['Eurostar 9014', 'gates', '10:01']);
    expect(told('10:10')).toEqual(['Eurostar 9014', 'departs', '10:31']);
    expect(told('10:31')).toEqual(['TGV 9575', 'arrive', '14:45']);
  });

  it('is the departure where nothing is advised', () => {
    const n = next([leg({ starts: wall('2030-03-08T12:00', PARIS, '2030-03-08T11:00:00Z') })], on('08:00'))!;
    expect([n.stage, n.source]).toEqual(['departs', 'departure']);
  });

  it('waits for a late train, but asks you to be there by the booked time: a delay can shrink', () => {
    const late = lateBy(45);
    expect(next([late], on('10:50'))!.at).toEqual(on('11:16'));
    expect(next([late], on('08:00'))!.beThere).toEqual(on('09:01'));
  });

  it('is never a cancelled train, nor a hotel', () => {
    const gone = { ...eurostar, status: { ...looked('2030-03-08T08:00:00Z', null, null), cancelled: true } };
    const bed = { ...hotel, starts: wall('2030-03-08T09:00', PARIS, '2030-03-08T08:30:00Z') };
    expect(next([{ ...eurostar, cancelled: true }, gone, bed, tgv], on('08:00'))!.leg).toBe(tgv);
    expect(next(TRIP, new Date('2030-03-11T00:00:00Z'))).toBeNull();
  });
});

describe('at the station', () => {
  const fix = (lat: number, lon: number, accuracy = 20) => ({ lat, lon, accuracy });

  it('measures distance on the Earth', () => {
    // St Pancras to Paris Gare du Nord is about 343 km.
    expect(metres(ST_PANCRAS.geo!, { lat: 48.88111, lon: 2.35528 }) / 1000).toBeCloseTo(343, -1);
  });

  it('counts a fix in the station, not one across town, and not a vague one', () => {
    expect(at(ST_PANCRAS.geo, fix(51.5312, -0.1262))).toBe(true);
    expect(at(ST_PANCRAS.geo, fix(51.5007, -0.1246))).toBe(false); // Westminster
    expect(at(ST_PANCRAS.geo, fix(51.53, -0.12528, 5_000))).toBe(false);
    expect(at(null, fix(51.53, -0.12528))).toBe(false);
    expect(at(ST_PANCRAS.geo, null)).toBe(false);
  });

  it('skips being there by, once you are: by the server while its word stands, or by a fix', () => {
    const told = (here_until: string | null, f: Parameters<typeof next>[2] = null) => {
      const n = next([{ ...eurostar, here_until }], on('08:50'), f)!;
      return [n.here, n.stage];
    };
    expect(told(null)).toEqual([false, 'arrive']);
    expect(told('2030-03-08T09:10:00Z')).toEqual([true, 'gates']);
    expect(told('2030-03-08T08:40:00Z')).toEqual([false, 'arrive']);
    expect(told(null, fix(51.5312, -0.1262))).toEqual([true, 'gates']);
  });
});

describe('on board', () => {
  it('is the ride under way, by its expected times', () => {
    const ride = riding(TRIP, on('11:40'))!;
    expect(ride.leg).toBe(eurostar);
    expect(ride.done).toBeCloseTo(0.5, 1);
    expect(riding(TRIP, on('12:49'))).toBeNull();
    const late = lateBy(12);
    expect(riding([late], on('10:35'))).toBeNull();
    expect(riding([late], on('12:55'))!.arrives).toEqual(on('13:01'));
  });

  it('is never a night in a hotel', () => {
    const night = {
      ...hotel,
      starts: wall('2030-03-08T15:00', PARIS, '2030-03-08T14:00:00Z'),
      ends: wall('2030-03-10T11:00', PARIS, '2030-03-10T10:00:00Z'),
    };
    expect(riding([night], on('20:00'))).toBeNull();
  });

  it('says whether the next train is still made', () => {
    expect(riding(TRIP, on('11:40'))!.then).toMatchObject({ onward: tgv, spare: 105 });
  });
});

describe('a change of trains', () => {
  it('has to fit the walk and being there on time', () => {
    // In at 12:49, there by 14:45, and the 11 minutes the server routed.
    expect(connection(eurostar, tgv)).toEqual({ walk: 11, routed: true, spare: 105, onward: tgv });
    // Estimated until it has: about 530 m as the crow flies.
    expect(connection(eurostar, { ...tgv, walk: null })).toMatchObject({ walk: 9, routed: false, spare: 107 });
  });

  it('is on foot nowhere at one station', () => {
    const onward = { ...tgv, from: eurostar.to, walk: null };
    expect(connection(eurostar, onward)).toMatchObject({ walk: null, spare: 116 });
  });

  it('is too short once the first train runs late enough, and still to the train booked', () => {
    expect(connection(lateBy(112), tgv)!.spare).toBe(-7);
    // In after the other has left: missed, not another change.
    const late = lateBy(140);
    expect(onwardOf(late, [late, tgv])).toBe(tgv);
    expect(connection(late, tgv)!.spare).toBe(-35);
  });

  it('is not the train back in the evening, nor a cancelled one', () => {
    const evening = {
      ...tgv,
      starts: wall('2030-03-08T20:10', PARIS, '2030-03-08T19:10:00Z'),
      status: looked('2030-03-08T12:00:00Z', call('2030-03-08T19:10:00Z', null), null),
    };
    expect(onwardOf(eurostar, [eurostar, evening])).toBeNull();
    expect(onwardOf(eurostar, [eurostar, { ...tgv, cancelled: true }])).toBeNull();
  });
});
