import { describe, expect, it } from 'vitest';

import { LONDON, PARIS, at, call, eurostar, leg, looked, when } from './testing/bookings';
import { city, clockAt, dayKey, dayWord, isPast, isStale, late, longDay, sameClock, span } from './when';

describe('a moment as the clock there shows it', () => {
  it('is the booked wall time, in its own zone', () => {
    expect(clockAt(at('2030-03-08T15:55', PARIS, '2030-03-08T14:55:00Z'), null, LONDON)).toEqual({
      time: '15:55',
      zone: PARIS,
      at: '2030-03-08T14:55:00Z',
    });
  });

  it('moves with the train, still in its own zone', () => {
    const { time } = clockAt(eurostar.ends, call('2030-03-08T12:49:00Z', '2030-03-08T13:01:00Z'), LONDON);
    expect(time).toBe('14:01');
  });

  it('invents no zone for a wall time that came without one', () => {
    expect(clockAt(when({ local: '2030-03-08T15:00' }), null, LONDON)).toEqual({ time: '15:00', zone: null, at: null });
    // Its instant is known: a delay moves the wall time as far.
    const offset = when({ local: '2030-03-08T15:55', utc: '2030-03-08T14:55:00Z' });
    expect(clockAt(offset, call('2030-03-08T14:55:00Z', '2030-03-08T15:15:00Z'), LONDON).time).toBe('16:15');
  });

  it('tells an instant with no place by the reader’s clock, and a day alone by none', () => {
    const instant = when({ local: '2030-07-08', utc: '2030-07-08T12:49:00Z' });
    expect(clockAt(instant, null, LONDON)).toMatchObject({ time: '13:49', zone: LONDON });
    expect(clockAt(when({ local: '2030-03-08' }), null, LONDON).time).toBe('');
  });

  it('names a zone by its city, and knows two that read alike', () => {
    expect(city('America/New_York')).toBe('New York');
    expect(sameClock('2030-03-08T12:00:00Z', PARIS, 'Europe/Berlin')).toBe(true);
    expect(sameClock('2030-03-08T12:00:00Z', PARIS, LONDON)).toBe(false);
  });
});

describe('days in words', () => {
  const today = '2030-03-06'; // a Wednesday

  it('are near ones by name, and further ones by date', () => {
    expect(['2030-03-06', '2030-03-07', '2030-03-08', '2030-03-13'].map((d) => dayWord(d, today))).toEqual([
      'today',
      'tomorrow',
      'Friday',
      '13 March',
    ]);
    expect(longDay('2030-03-08', today)).toBe('Friday 8 March');
  });

  it('name the year once it is another one, unless the day is close', () => {
    expect(dayWord('2029-12-03', today)).toBe('3 December 2029');
    expect(dayWord('2029-12-29', '2030-01-02')).toBe('29 December');
  });

  it('span a trip as briefly as they can', () => {
    expect(span('2030-03-08', '2030-03-10', today)).toBe('Friday to Sunday');
    expect(span('2030-03-06', '2030-03-07', today)).toBe('Today to tomorrow');
    expect(span('2030-04-08', '2030-04-10', today)).toBe('8–10 April');
    expect(span('2029-09-30', '2029-10-08', today)).toBe('30 September – 8 October 2029');
    expect(span('2030-02-21', '2030-02-21', today)).toBe('21 February');
  });
});

describe('a leg in time', () => {
  it('falls on its day where it happens', () => {
    expect(dayKey(at('2030-03-08T00:20', PARIS, '2030-03-07T23:20:00Z'), LONDON)).toBe('2030-03-08');
    expect(dayKey(when({ utc: '2030-03-08T12:00:00Z' }), LONDON)).toBe('2030-03-08');
    expect(dayKey(when(), LONDON)).toBe('');
  });

  it('is past once its end has passed', () => {
    const now = new Date('2030-03-10T12:00:00Z');
    const over = (starts: Partial<Parameters<typeof when>[0]>, ends = {}) =>
      isPast(leg({ starts: when(starts), ends: when(ends) }), now, LONDON);
    expect(over({ utc: '2030-03-10T11:00:00Z' })).toBe(true);
    expect(over({ utc: '2030-03-10T11:00:00Z' }, { utc: '2030-03-10T13:00:00Z' })).toBe(false);
    // A wall time without a zone counts by its day.
    expect(over({ local: '2030-03-10T09:00' })).toBe(false);
    expect(over({ local: '2030-03-09T23:00' })).toBe(true);
    expect(over({})).toBe(false);
  });

  it('is not past while it runs late', () => {
    const status = looked('2030-03-08T12:50:00Z', null, call('2030-03-08T12:49:00Z', '2030-03-08T13:30:00Z'));
    const now = new Date('2030-03-08T13:00:00Z');
    expect(isPast(eurostar, now, LONDON)).toBe(true);
    expect(isPast({ ...eurostar, status }, now, LONDON)).toBe(false);
  });

  it('is late from three minutes', () => {
    const by = (expected: string | null) => late(call('2030-03-08T12:49:00Z', expected));
    expect(by('2030-03-08T12:51:00Z')).toBeNull();
    expect(by('2030-03-08T12:52:00Z')).toBe(3);
    expect(by('2030-03-08T12:40:00Z')).toBeNull();
    expect(by(null)).toBeNull();
  });
});

describe('a stale status', () => {
  const checked = (checked_at: string, source = 'Transitous') => ({
    ...eurostar,
    status: { ...looked(checked_at, null, null), source },
  });

  it('is one the server stopped refreshing near departure: after 10 minutes', () => {
    const now = new Date('2030-03-08T09:31:00Z');
    expect(isStale(checked('2030-03-08T09:26:00Z'), now)).toBe(false);
    expect(isStale(checked('2030-03-08T09:16:00Z'), now)).toBe(true);
  });

  it('is, the day before, two hours old', () => {
    const now = new Date('2030-03-07T20:00:00Z');
    expect(isStale(checked('2030-03-07T19:00:00Z'), now)).toBe(false);
    expect(isStale(checked('2030-03-07T17:30:00Z'), now)).toBe(true);
  });

  it('is never an email, which dates itself', () => {
    expect(isStale(checked('2030-03-08T02:00:00Z', 'Eurostar email'), new Date('2030-03-08T09:31:00Z'))).toBe(false);
  });
});
