import { describe, expect, it } from 'vitest';

import { Leg, When } from './models';
import { city, clockOf, dayOf, isPast, isStale } from './when';

const w = (p: Partial<When>): When => ({ local: null, zone: null, utc: null, ...p });

function leg(starts: When, ends: When = w({})): Leg {
  return {
    kind: 'train',
    reference: null,
    provider: null,
    name: null,
    from: null,
    to: null,
    starts,
    ends,
    seat: null,
    ticket: null,
    tickets: [],
    cancelled: false,
    arrive_by: w({}),
    be_there: null,
    leave: null,
    here_until: null,
    walk: null,
    home_way: null,
    messages: [],
    status: null,
  };
}

describe('when', () => {
  it('prints a wall time as written, with its zone named', () => {
    const t = w({ local: '2030-03-07T15:55', zone: 'Europe/Paris', utc: '2030-03-07T14:55:00Z' });
    expect(clockOf(t)).toBe('15:55 Paris time');
    expect(dayOf(t)).toBe('Thu 7 Mar');
  });

  it('invents no zone for a wall time that came without one', () => {
    expect(clockOf(w({ local: '2030-03-10T12:08' }))).toBe('12:08');
  });

  it('says UTC for an instant with no wall time', () => {
    expect(clockOf(w({ utc: '2030-03-10T11:08:00Z' }))).toBe('11:08 UTC');
  });

  it('gives no clock for a date alone', () => {
    expect(clockOf(w({ local: '2030-03-10' }))).toBe('');
  });

  it('names a zone by its city', () => {
    expect(city('America/New_York')).toBe('New York');
  });

  it('calls a leg past once its end has passed', () => {
    const now = new Date('2030-03-10T12:00:00Z');
    expect(isPast(leg(w({ utc: '2030-03-10T11:00:00Z' })), now)).toBe(true);
    expect(isPast(leg(w({}), w({ utc: '2030-03-10T13:00:00Z' })), now)).toBe(false);
    // A zoneless wall time counts by date: the same day is still upcoming.
    expect(isPast(leg(w({ local: '2030-03-10T09:00' })), now)).toBe(false);
    expect(isPast(leg(w({ local: '2030-03-09T23:00' })), now)).toBe(true);
  });

  it('keeps a late train upcoming until its expected arrival', () => {
    const booked = leg(w({ utc: '2030-03-10T10:00:00Z' }), w({ utc: '2030-03-10T11:00:00Z' }));
    const late = {
      ...booked,
      status: {
        source: 'Transitous',
        checked_at: '2030-03-10T11:30:00Z',
        departure: null,
        arrival: {
          scheduled: '2030-03-10T11:00:00Z',
          expected: '2030-03-10T12:30:00Z',
          track: null,
          scheduled_track: null,
          cancelled: false,
        },
        cancelled: false,
        real_time: true,
      },
    };
    const now = new Date('2030-03-10T12:00:00Z');
    expect(isPast(booked, now)).toBe(true);
    expect(isPast(late, now)).toBe(false);
  });
});

describe('a stale status', () => {
  const looked = (checked: string, source = 'Transitous') => ({
    ...leg(w({ utc: '2030-03-10T15:00:00Z' }), w({ utc: '2030-03-10T18:00:00Z' })),
    status: {
      source,
      checked_at: checked,
      departure: null,
      arrival: null,
      cancelled: false,
      real_time: true,
    },
  });

  it('is one the poller stopped refreshing near departure: after 10 minutes', () => {
    const now = new Date('2030-03-10T14:00:00Z');
    expect(isStale(looked('2030-03-10T13:55:00Z'), now)).toBe(false);
    expect(isStale(looked('2030-03-10T13:45:00Z'), now)).toBe(true);
  });

  it('the day before, after two hours', () => {
    const now = new Date('2030-03-09T20:00:00Z');
    expect(isStale(looked('2030-03-09T19:00:00Z'), now)).toBe(false);
    expect(isStale(looked('2030-03-09T17:30:00Z'), now)).toBe(true);
  });

  it('is never an email, which dates itself', () => {
    expect(isStale(looked('2030-03-10T08:00:00Z', 'Eurostar email'), new Date('2030-03-10T14:00:00Z'))).toBe(false);
  });
});
