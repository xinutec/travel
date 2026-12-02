import { describe, expect, it } from 'vitest';

import { Unread } from '../../models';
import { bySender, organisation } from './groups';

const msg = (id: number, sender: string, received_at: string): Unread => ({
  id,
  gmail_id: `g${id}`,
  received_at,
  sender,
  subject: `s${id}`,
  error: null,
});

describe('organisation', () => {
  it('folds an organisation’s subdomains together', () => {
    expect(organisation('Booking.com <noreply@sg.booking.com>')).toBe('booking.com');
    expect(organisation('noreply@property.booking.com')).toBe('booking.com');
    expect(organisation('Eurostar <noreply@e.eurostar.com>')).toBe('eurostar.com');
  });

  it('keeps a country’s second level, so .co.uk is not one sender', () => {
    expect(organisation('Greater Anglia <x@info.greateranglia.co.uk>')).toBe('greateranglia.co.uk');
    expect(organisation('a@mail.example.com.au')).toBe('example.com.au');
  });

  it('leaves a two-label domain and a country top level alone', () => {
    expect(organisation('a@ns.nl')).toBe('ns.nl');
    expect(organisation('a@order.info.sbb.ch')).toBe('sbb.ch');
  });
});

describe('bySender', () => {
  it('puts the sender with the newest mail first, its mail newest first', () => {
    const groups = bySender([
      msg(1, 'a@sg.booking.com', '2026-11-01T10:00:00Z'),
      msg(2, 'Eurostar <b@eurostar.com>', '2026-11-20T10:00:00Z'),
      msg(3, 'c@booking.com', '2026-11-25T10:00:00Z'),
    ]);
    expect(groups.map((g) => g.key)).toEqual(['booking.com', 'eurostar.com']);
    expect(groups[0].messages.map((m) => m.id)).toEqual([3, 1]);
  });
});
