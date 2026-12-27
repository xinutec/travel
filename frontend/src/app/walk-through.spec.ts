import { describe, expect, it, vi } from 'vitest';

import { LONDON, PARIS, TRIP, eurostarBack, hotel, toHome, when } from './testing/bookings';
import { tripsOf } from './trips';
import { clockIn } from './when';
import { stepsOf } from './walk-through';

describe('a walk through a trip', () => {
  const legs = [...TRIP.slice(0, -1), { ...eurostarBack, home_way: toHome }];
  const steps = stepsOf(tripsOf(legs, LONDON)[0], LONDON);

  it('comes by every screen of it, in order', () => {
    expect(steps.map((s) => `${s.moment.title}: ${s.moment.answer?.say}`)).toEqual([
      'Strasbourg: Tomorrow, be at London St Pancras by',
      'Strasbourg: Be at London St Pancras by',
      'London St Pancras: Gates close',
      'London St Pancras: Leaves at',
      'Eurostar 9014: In Paris at',
      'Strasbourg: Be at Paris Est by',
      'Paris Est: Leaves at',
      'TGV 9575: In Strasbourg at',
      'Strasbourg: In Strasbourg until',
      'Strasbourg: TGV 9578 leaves tomorrow at',
      'Strasbourg: TGV 9578 leaves at',
      'Strasbourg: Leaves at',
      'TGV 9578: In Paris at',
      'Strasbourg: Be at Paris Gare du Nord by',
      'Paris Gare du Nord: Gates close',
      'Paris Gare du Nord: Leaves at',
      'Eurostar 9045: In London at',
      'Going home: Home by',
    ]);
  });

  it('sees each at a time while it lasts, by the clock there', () => {
    const aboard = steps.find((s) => s.moment.title === 'Eurostar 9014')!;
    expect(aboard.moment.track?.stretches[0].done).toBeCloseTo(0.5, 1);
    const between = steps.find((s) => s.moment.answer?.say === 'Be at Paris Est by')!;
    expect(between.reader).toBe(PARIS);
    // On the spot, the clock there needs no naming.
    expect(between.moment.answer?.lead).toMatch(/^in \d/);
    expect(clockIn(between.at, between.reader) > '13:49').toBe(true);
  });

  it('makes each clock once, not each time it tells one, over weeks of hotels', () => {
    const night = (n: number) => `2030-03-${String(n).padStart(2, '0')}`;
    const beds = Array.from({ length: 20 }, (_, i) => ({
      ...hotel,
      reference: `N${i}`,
      starts: when({ local: night(i + 1) }),
      ends: when({ local: night(i + 2) }),
    }));
    const Clock = Intl.DateTimeFormat;
    const clocks = vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (locale, options) {
      return new Clock(locale, options);
    });
    stepsOf(tripsOf([...beds, eurostarBack], LONDON)[0], LONDON);
    // It tells some twenty thousand times.
    expect(clocks.mock.calls.length).toBeLessThan(20);
    clocks.mockRestore();
  });

  it('is what little there is for a bed alone', () => {
    const steps = stepsOf(tripsOf([hotel], LONDON)[0], LONDON);
    expect(steps.map((s) => `${s.moment.answer?.say} ${s.moment.answer?.value}`)).toEqual([
      'Next trip tomorrow',
      'In Strasbourg until Sunday',
    ]);
  });
});
