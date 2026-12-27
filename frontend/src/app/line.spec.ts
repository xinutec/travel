import { describe, expect, it } from 'vitest';

import { Row, ahead, below, clockChanges, dayLine, daysOf, details } from './line';
import { Leg } from './models';
import {
  LONDON,
  PARIS,
  TRIP,
  at,
  call,
  concert,
  eurostar,
  eurostarBack,
  flight,
  hotel,
  lateBy,
  leg,
  looked,
  place,
  tgv,
  tgvAfter,
  tgvSouth,
  toHome,
  toStation,
  when,
} from './testing/bookings';

const FRIDAY = '2030-03-08';
const SUNDAY = '2030-03-10';
const early = new Date('2030-03-07T12:00:00Z');

/** A row in words: "10:31 Eurostar 9014 | from London St Pancras | … >ride". */
const says = (r: Row) =>
  [`${r.clock.time} ${r.title}`.trim(), ...r.facts.map((f) => (f.tone === 'act' ? `!${f.text}` : f.text)), `>${r.onward}`].join(
    ' | ',
  );
const line = (legs: Leg[], day: string, now = early) => dayLine(legs, day, now, LONDON);

describe('a day as a line', () => {
  it('goes from stop to stop, each on the clock of its place, and ends in bed', () => {
    expect(line(TRIP, FRIDAY).map(says)).toEqual([
      '10:31 Eurostar 9014 | from London St Pancras | Coach 4, seat 32 | be there by 09:01 | gates close 10:01 | >ride',
      '13:49 Paris Gare du Nord | 11 min walk | 1 h 40 to spare | >walk',
      '15:55 TGV 9575 | from Paris Est | Coach 12, seat 61 | >ride',
      '17:42 Strasbourg | >walk',
      'Hôtel Exemple | until Sunday | check in from 15:00 | 1 Rue Exemple, Strasbourg | >end',
    ]);
  });

  it('begins the last day with checking out, and ends at home', () => {
    const legs = [...TRIP.slice(0, -1), { ...eurostarBack, home_way: toHome }];
    expect(line(legs, SUNDAY).map(says)).toEqual([
      'Hôtel Exemple | check out by 11:00 | >walk',
      '12:46 TGV 9578 | from Strasbourg | >ride',
      '14:34 Paris Est | 11 min walk | 1 h 08 to spare | >walk',
      '17:13 Eurostar 9045 | from Paris Gare du Nord | >ride',
      '18:32 London St Pancras | >walk',
      '18:55 Metropolitan, then Bus 182 | from Example Cross | >ride',
      '19:31 Home | >end',
    ]);
    // Once the way home is no longer worth showing, the line ends at the station.
    const after = new Date('2030-03-11T09:00:00Z');
    expect(line(legs, SUNDAY, after).at(-1)!.title).toBe('London St Pancras');
  });

  it('starts with the way to the station, once it is planned', () => {
    const planned = [{ ...eurostar, leave: toStation }];
    expect(line(planned, FRIDAY).map(says)).toEqual([
      '08:21 Metropolitan | from Example Park | leave at 08:06 | >ride',
      '08:51 London St Pancras | be there by 09:01 | gates close 10:01 | >walk',
      '10:31 Eurostar 9014 | Coach 4, seat 32 | >ride',
      '13:49 Paris Gare du Nord | >end',
    ]);
    const walked = [{ ...eurostar, leave: { ...toStation, ride: null } }];
    expect(says(line(walked, FRIDAY)[0])).toBe('08:06 On foot | >walk');
    // There, or gone: the way there is behind.
    expect(line([{ ...planned[0], here_until: '2030-03-08T09:30:00Z' }], FRIDAY)).toHaveLength(2);
    expect(line(planned, FRIDAY, new Date('2030-03-08T11:00:00Z'))).toHaveLength(2);
  });

  it('crosses town by the last ride that is there in time', () => {
    const legs = [eurostar, tgvSouth];
    expect(line(legs, FRIDAY).map(says).slice(1, 5)).toEqual([
      '13:49 Paris Gare du Nord | 1 h 32 to spare | >walk',
      '15:29 RER D | from Gare du Nord | leave at 15:26 | >ride',
      '15:41 Paris Gare de Lyon | be there by 15:45 | >walk',
      '15:55 TGV 6619 | Coach 12, seat 61 | >ride',
    ]);
    // There already: only the train.
    const there = [eurostar, { ...tgvSouth, here_until: '2030-03-08T14:55:00Z' }];
    expect(line(there, FRIDAY)[2].title).toBe('TGV 6619');
  });

  it('is due at an airport, and at one gate', () => {
    expect(line([flight], '2030-04-05').map(says)).toEqual([
      '12:10 LX 9999 | from Geneva Airport | Seat 14C | be there by 10:10 | gate closes 11:55 | >ride',
      '13:40 Rome–Fiumicino Leonardo da Vinci | >end',
    ]);
  });

  it('says how the trains run', () => {
    const late = lateBy(112);
    const rows = line([late, tgvAfter(112)], FRIDAY);
    expect(says(rows[0])).toContain('12:23 Eurostar 9014 | from London St Pancras | !1 h 52 late');
    expect(says(rows[1])).toBe('15:41 Paris Gare du Nord | !1 h 52 late | platform 5 | 11 min walk | !12 min short | >walk');
    expect(rows[1].moved).toBe(true);
    const moved = { ...tgv, status: looked('2030-03-08T14:00:00Z', call('2030-03-08T14:55:00Z', null, '10', '9'), null) };
    expect(says(line([moved], FRIDAY)[0])).toContain('!platform 10, not 9');
  });

  it('breaks where a train is cancelled', () => {
    const rows = line([eurostar, { ...tgv, cancelled: true }, hotel], FRIDAY);
    expect(rows.map((r) => [r.title, r.onward])).toEqual([
      ['Eurostar 9014', 'ride'],
      ['Paris Gare du Nord', 'walk'],
      ['TGV 9575', 'end'],
      ['Hôtel Exemple', 'end'],
    ]);
    expect(rows[2].facts[0]).toEqual({ text: 'cancelled', tone: 'act' });
  });

  it('takes what little a booking gives', () => {
    // A boarding pass by its day alone; a day ticket; a night train; a train by its number.
    const pass = leg({
      kind: 'flight',
      name: 'XX 1337',
      from: place('Zürich', 'Zürich'),
      to: place('Lisbon', 'Lisbon'),
      starts: when({ local: FRIDAY }),
    });
    const ticket = leg({ kind: 'ticket', name: 'City Ticket', starts: when({ local: `${FRIDAY}T08:48` }), ends: when({ local: `${FRIDAY}T09:48` }) });
    expect(line([pass, ticket], FRIDAY).map(says)).toEqual([
      '08:48 City Ticket | until 09:48 | >walk',
      'XX 1337 | from Zürich | >ride',
      'Lisbon | >end',
    ]);
    const night = leg({
      name: '295',
      to: place('Venezia', 'Venezia'),
      starts: at(`${FRIDAY}T20:12`, PARIS, '2030-03-08T19:12:00Z'),
      ends: at('2030-03-09T10:34', PARIS, '2030-03-09T09:34:00Z'),
    });
    expect(line([night], FRIDAY).map(says)).toEqual(['20:12 Train 295 | >ride', '10:34 Venezia | the next day | >end']);
    expect(line([concert], '2030-02-21').map(says)).toEqual(['19:30 The Example Players | Example Hall | until 22:00 | >end']);
  });

  it('does not check out of a hotel booked on for another night', () => {
    const more = { ...hotel, starts: when({ local: SUNDAY }), ends: when({ local: '2030-03-11' }) };
    expect(line([hotel, more], SUNDAY).map(says)).toEqual(['Hôtel Exemple | until Monday | 1 Rue Exemple, Strasbourg | >end']);
    // On the day itself, as one would say it.
    expect(says(line([more], SUNDAY, new Date('2030-03-10T12:00:00Z'))[0])).toContain('until tomorrow');
    const long = { ...more, ends: when({ local: '2030-03-21' }) };
    expect(says(line([long], SUNDAY)[0])).toContain('until 21 March');
  });

  it('has the days on which something begins or ends', () => {
    expect(daysOf(TRIP, LONDON)).toEqual([FRIDAY, SUNDAY]);
  });
});

describe('now on the line', () => {
  const rows = line(TRIP, FRIDAY, new Date('2030-03-08T11:40:00Z'));

  it('is as far along the ride as the time is', () => {
    expect(rows.map((r) => r.past)).toEqual([true, false, false, false, false]);
    expect(rows[0].done).toBeCloseTo(0.5, 1);
    expect(rows[1].done).toBe(0);
    expect(line(TRIP, FRIDAY, new Date('2030-03-08T14:00:00Z')).map((r) => r.done)).toEqual([1, 0, 0, 0, 0]);
  });

  it('leaves what is ahead, and what is below a row', () => {
    expect(ahead(rows).map((r) => r.title)).toEqual(['Paris Gare du Nord', 'TGV 9575', 'Strasbourg', 'Hôtel Exemple']);
    expect(ahead(line(TRIP, FRIDAY, new Date('2030-03-09T09:00:00Z')))).toEqual([]);
    expect(below(rows, rows[1].id)[0].title).toBe('TGV 9575');
  });
});

describe('whose clock it is', () => {
  const changes = (rows: Row[], reader: string) =>
    [...clockChanges(rows, reader)].map(([id, zone]) => [rows.find((r) => r.id === id)!.title, zone]);

  it('is said where it changes, and at the start when it is not the reader’s', () => {
    const rows = line(TRIP, FRIDAY);
    expect(changes(rows, LONDON)).toEqual([['Paris Gare du Nord', 'Paris time']]);
    expect(changes(rows, PARIS)).toEqual([
      ['Eurostar 9014', 'London time'],
      ['Paris Gare du Nord', 'Paris time'],
    ]);
    // Cut to what is ahead, the first row says it.
    expect(changes(rows.slice(2), LONDON)).toEqual([['TGV 9575', 'Paris time']]);
  });
});

describe('what a booking opens to', () => {
  it('is its reference and fare, why to be there then, and where its times are from', () => {
    const late = { ...lateBy(12), ticket: 'Plus' };
    expect(details(late, LONDON)).toEqual([
      ['Booking', 'TESTES'],
      ['Ticket', 'Plus'],
      ['Booked for', '10:31, in at 13:49'],
      ['Be there', 'by 09:01: as Eurostar asked'],
      ['Times', 'live, from Transitous at 10:20'],
    ]);
    expect(details(tgv, LONDON)).toEqual([
      ['Booking', 'TESTTG'],
      ['With', 'SNCF'],
      ['Be there', 'by 15:45: Doors close ten minutes before'],
    ]);
    expect(details(leg(), LONDON)).toEqual([]);
  });
});
