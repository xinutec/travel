import { describe, expect, it } from 'vitest';

import { LONDON, TRIP, concert, eurostar, hotel, leg, place, tgv, when } from './testing/bookings';
import { beginning, isOver, strokes, tripsOf } from './trips';

describe('trips', () => {
  const [concertTrip, strasbourg] = tripsOf([...TRIP, concert, leg({ trip: null })], LONDON);

  it('are the server’s, in the order they begin, from their first day to their last', () => {
    expect([concertTrip.title, strasbourg.title]).toEqual(['The Example Players', 'Strasbourg']);
    expect([strasbourg.first, strasbourg.last]).toEqual(['2030-03-08', '2030-03-10']);
    expect(strasbourg.legs).toEqual(TRIP);
  });

  it('are over from the day after, a late last train aside', () => {
    const over = (t: string) => isOver(strasbourg, new Date(t), LONDON);
    expect(over('2030-03-10T23:00:00Z')).toBe(false);
    expect(over('2030-03-11T00:10:00Z')).toBe(true);
  });

  it('draw as one small line: rides by their length, changes, and the stay', () => {
    expect(strokes(strasbourg).map((s) => (s.kind === 'ride' ? s.minutes : s.kind))).toEqual([
      138,
      'change',
      107,
      'stay',
      108,
      'change',
      139,
    ]);
    expect(strokes(concertTrip)).toEqual([]);
    // Two hotels in a row are one stay; a cancelled train is not drawn.
    const odd = { ...strasbourg, legs: [eurostar, hotel, hotel, { ...tgv, cancelled: true }] };
    expect(strokes(odd).map((s) => s.kind)).toEqual(['ride', 'stay']);
  });

  it('say how they begin', () => {
    const begins = (l: Parameters<typeof leg>[0]) => beginning({ ...strasbourg, legs: [leg(l)] }, LONDON);
    expect(beginning(strasbourg, LONDON)).toBe('Be at London St Pancras by 09:01');
    expect(beginning(concertTrip, LONDON)).toBe('19:30, Example Hall');
    expect(begins({ ...tgv, be_there: null })).toBe('TGV 9575 at 15:55 from Paris Est');
    // A boarding pass gives the day alone.
    const day = { starts: when({ local: '2030-03-08' }), from: place('Zürich', 'Zürich'), to: place('Lisbon', 'Lisbon') };
    expect(begins({ kind: 'flight', name: 'XX 1337', ...day })).toBe('XX 1337, Zürich to Lisbon');
    expect(begins({ kind: 'lodging', name: 'Hôtel Exemple' })).toBe('Hôtel Exemple');
    expect(begins({ kind: 'lodging', name: 'Strasbourg' })).toBe('');
  });
});
