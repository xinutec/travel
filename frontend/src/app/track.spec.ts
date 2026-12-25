import { describe, expect, it } from 'vitest';

import { LONDON, commute, lateBy, toHome } from './testing/bookings';
import { riding } from './timeline';
import { commuteTrack, homeTrack, rideTrack } from './track';

const at = (time: string) => new Date(`2030-03-06T${time}:00Z`);

describe('the commute as one line', () => {
  it('is the walk, then the train, to work', () => {
    expect(commuteTrack(commute, at('08:15'))).toEqual({
      stretches: [
        { kind: 'walk', colour: null, minutes: 14, at: '14\u00a0min', name: 'walk', done: 0 },
        { kind: 'ride', colour: 'var(--line-metropolitan)', minutes: 28, at: '08:41', name: 'Metropolitan', done: 0 },
      ],
      at: '09:09',
      name: 'work',
    });
  });

  it('says a walk that is not measured yet is roughly so, and a change', () => {
    const c = { ...commute, walk: { ...commute.walk, source: 'planner' as const }, catches: [commute.catches[1]] };
    expect(commuteTrack(c, at('08:15'))!.stretches.map((s) => [s.at, s.name])).toEqual([
      ['~14\u00a0min', 'walk'],
      ['08:49', 'Jubilee, 1 change'],
    ]);
  });

  it('is the train alone from the door on, and on it as far as it is', () => {
    expect(commuteTrack({ ...commute, phase: 'way' }, at('08:30'))!.stretches).toHaveLength(1);
    expect(commuteTrack({ ...commute, phase: 'aboard' }, at('08:55'))!.stretches[0].done).toBe(0.5);
    expect(commuteTrack({ ...commute, phase: 'aboard' }, at('09:20'))!.stretches[0].done).toBe(1);
    expect(commuteTrack({ ...commute, catches: [] }, at('08:15'))).toBeNull();
  });
});

describe('a journey as one line', () => {
  it('is the ride under way, from town to station', () => {
    const track = rideTrack(riding([lateBy(12)], new Date('2030-03-08T11:52:00Z'))!, LONDON);
    expect(track).toMatchObject({ at: 'Paris Gare du Nord', name: 'platform 5' });
    expect(track.stretches[0]).toMatchObject({ at: 'London', name: 'left\u00a010:43', colour: 'var(--ride-eurostar)' });
    expect(track.stretches[0].done).toBeCloseTo(0.5, 1);
  });

  it('is the way home, on foot when that is all it is', () => {
    expect(homeTrack(toHome, LONDON)).toMatchObject({ at: '19:31', name: 'home' });
    const walk = homeTrack({ ...toHome, ride: null, then: [] }, LONDON)!;
    expect(walk.stretches.map((s) => [s.at, s.name])).toEqual([['18:44', 'on foot']]);
    expect(homeTrack({ ...toHome, arrives: null }, LONDON)).toBeNull();
  });
});
