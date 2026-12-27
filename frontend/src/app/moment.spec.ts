import { describe, expect, it } from 'vitest';

import { Commute, Leg } from './models';
import { momentOf } from './moment';
import {
  LONDON,
  PARIS,
  TRIP,
  call,
  commute,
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
  tgvBack,
  tgvSouth,
  toHome,
  toStation,
  when,
} from './testing/bookings';
import { tripsOf } from './trips';

/** What is on the screen at `time`, by a clock in London unless said. */
const moment = (time: string, legs: Leg[], c: Commute | null = null, reader = LONDON) =>
  momentOf(tripsOf(legs, reader), c, new Date(time), reader);

/** Its bar and its answer, in words; what is wrong marked with a "!". */
function says(m: ReturnType<typeof moment>): string[] {
  const a = m.answer;
  if (!a) return [m.title];
  return [m.title, `${a.say} ${a.value}`, a.lead, a.rest, a.wrong && `!${a.wrong}`].filter((s) => !!s) as string[];
}

const withPlan = [{ ...eurostar, leave: toStation }, tgv, hotel, tgvBack, eurostarBack];

describe('a trip, moment by moment', () => {
  it('days before: how long still', () => {
    expect(says(moment('2030-03-02T10:00:00Z', TRIP))).toEqual(['Travel', 'Next trip in 6 days', 'Friday 8 March']);
    expect(says(moment('2030-02-10T10:00:00Z', TRIP))[1]).toBe('Next trip in 3 weeks');
    expect(says(moment('2029-12-20T10:00:00Z', TRIP))[1]).toBe('Next trip in 2 months');
  });

  it('the evening before: when to set off, roughly, or when to be there', () => {
    expect(says(moment('2030-03-07T19:00:00Z', withPlan))).toEqual([
      'Strasbourg',
      'Leave tomorrow about 08:06',
      'by car 08:14',
    ]);
    const m = moment('2030-03-07T19:00:00Z', TRIP);
    expect(says(m)).toEqual(['Strasbourg', 'Tomorrow, be at London St Pancras by 09:01', 'Eurostar 9014 at 10:31']);
    expect(m.day).toBe('2030-03-08');
  });

  it('before setting off: when, and the way by car while it is still one', () => {
    const at = (t: string) => says(moment(`2030-03-08T${t}:00Z`, withPlan));
    expect(at('07:44')).toEqual(['Strasbourg', 'Leave at 08:06', 'in 22 min', 'by car 08:14']);
    expect(at('08:10')).toEqual(['Strasbourg', 'Leave now', 'be there by 09:01', 'by car 08:14']);
    expect(at('08:30')).toEqual(['Strasbourg', 'Leave now', 'be there by 09:01']);
  });

  it('at the station: the gates, then the train, with the ticket', () => {
    const there = { ...eurostar, here_until: '2030-03-08T10:31:00Z' };
    const m = moment('2030-03-08T09:12:00Z', [there, tgv]);
    expect(says(m)).toEqual(['London St Pancras', 'Gates close 10:01', 'in 49 min', 'leaves 10:31']);
    expect(m.ticket).toBe(there);
    expect(m.after).not.toBeNull();
    const status = looked('2030-03-08T10:04:00Z', call('2030-03-08T10:31:00Z', '2030-03-08T10:31:00Z', '7'), null);
    expect(says(moment('2030-03-08T10:05:00Z', [{ ...there, status }]))).toEqual([
      'London St Pancras',
      'Leaves at 10:31',
      'in 26 min',
      'platform 7 · on time',
    ]);
  });

  it('due at the station, seen there or not, has the ticket ready', () => {
    expect(moment('2030-03-08T09:00:00Z', TRIP).ticket).toBeNull();
    expect(moment('2030-03-08T09:01:00Z', TRIP).ticket).toBe(eurostar);
    // Nothing advised for the train back: from twenty minutes before.
    expect(moment('2030-03-10T11:20:00Z', TRIP).ticket).toBeNull();
    expect(moment('2030-03-10T11:26:00Z', TRIP).ticket).toBe(tgvBack);
  });

  it('on board: when it is in, by the clock there, how late, and whether the change is made', () => {
    const next = tgvAfter(12);
    const m = moment('2030-03-08T11:40:00Z', [lateBy(12), next]);
    expect(says(m)).toEqual(['Eurostar 9014', 'In Paris at 14:01', 'Paris time, in 1 h 21', '!12 min late']);
    expect(m.onward).toBe(next);
    expect(m.track?.stretches[0].at).toBe('London');
    // By a clock in Paris, the same time needs no naming.
    expect(says(moment('2030-03-08T11:40:00Z', [lateBy(12), tgv], null, PARIS))[2]).toBe('in 1 h 21');
    expect(says(moment('2030-03-08T11:40:00Z', [lateBy(1), tgv]))).toContain('on time');
  });

  it('between trains: where to be next, and the walk there', () => {
    const m = moment('2030-03-08T13:10:00Z', TRIP);
    expect(says(m)).toEqual(['Strasbourg', 'Be at Paris Est by 15:45', 'Paris time, in 1 h 35', '11 min walk']);
    expect(m.walk).toBe(tgv.walk);
  });

  it('between trains across town: when to set off', () => {
    const m = moment('2030-03-08T13:10:00Z', [eurostar, tgvSouth]);
    expect(says(m).slice(1)).toEqual(['Leave at 15:26', 'Paris time, in 1 h 16', 'by car 15:33']);
  });

  it('in between days: where you are, and until when', () => {
    expect(says(moment('2030-03-08T18:00:00Z', TRIP))).toEqual([
      'Strasbourg',
      'In Strasbourg until Sunday',
      'TGV 9578 at 12:46',
    ]);
    // Nothing booked back: until the hotel is.
    expect(says(moment('2030-03-08T18:00:00Z', [eurostar, tgv, hotel]))).toEqual([
      'Strasbourg',
      'In Strasbourg until Sunday',
    ]);
  });

  it('after the last train: when you are home, until that is over', () => {
    const legs = [...TRIP.slice(0, -1), { ...eurostarBack, home_way: toHome }];
    const m = moment('2030-03-10T18:40:00Z', legs);
    expect(says(m)).toEqual(['Going home', 'Home by 19:31', 'in 51 min', 'by car 19:22']);
    expect(m.track?.stretches.map((s) => s.name)).toEqual(['walk', 'Metropolitan, then Bus 182']);
    expect(says(moment('2030-03-10T21:40:00Z', legs))).toEqual(['Travel']);
  });

  it('is of the train as it runs: late, it has not left', () => {
    expect(says(moment('2030-03-08T10:40:00Z', [lateBy(45), tgv]))).toEqual([
      'London St Pancras',
      'Leaves at 11:16',
      'in 36 min',
      '!45 min late',
    ]);
  });
});

describe('a flight', () => {
  it('is hours at the airport, with the pass in hand, and its own gate', () => {
    const at = (t: string) => moment(`2030-04-05T${t}:00Z`, [flight], null, 'Europe/Zurich');
    expect(says(at('06:30'))).toEqual(['Rome', 'Be at Geneva Airport by 10:10', 'in 1 h 40', 'LX 9999 at 12:10']);
    expect(says(at('08:15'))).toEqual(['Geneva Airport', 'Gate closes 11:55', 'in 1 h 40', 'leaves 12:10']);
    expect(at('08:15').ticket).toBe(flight);
    expect(says(at('09:56')).slice(0, 2)).toEqual(['Geneva Airport', 'Leaves at 12:10']);
  });
});

describe('an evening out', () => {
  it('has its ticket up from an hour before until it ends', () => {
    const at = (t: string) => moment(`2030-02-21T${t}:00Z`, [concert]);
    expect(says(at('12:00'))).toEqual(['The Example Players', 'Starts at 19:30', 'in 7 h 30', 'Example Hall']);
    expect(at('18:29').ticket).toBeNull();
    expect(says(at('18:45'))).toEqual(['Example Hall', 'Starts at 19:30', 'in 45 min']);
    expect(at('18:45').ticket).toBe(concert);
    expect(says(at('19:35'))).toEqual(['The Example Players', 'Until 22:00', 'in 2 h 25', 'Example Hall']);
    expect(at('19:35').ticket).toBe(concert);
    expect(says(at('22:05'))).toEqual(['Travel']);
  });
});

describe('the commute', () => {
  const at = (time: string, c: Partial<Commute>, legs: Leg[] = []) =>
    moment(`2030-03-06T${time}:00Z`, legs, { ...commute, ...c });

  it('says when to leave, whether you will catch it, and when you are there', () => {
    expect(says(at('08:15', {}))).toEqual(['Wednesday', 'Leave by 08:27', 'in 12 min', 'at work 09:09']);
    expect(says(at('08:28', {}))).toEqual(['Wednesday', 'Leave now', 'for the 08:41', 'at work 09:09']);
    expect(says(at('08:32', { phase: 'way' }))).toEqual([
      'Wednesday',
      'You’ll catch the Metropolitan at 08:41',
      'in 9 min',
      'at work 09:09',
    ]);
    expect(says(at('08:38', { phase: 'station' }))).toEqual([
      'Wednesday',
      'Metropolitan towards Aldgate 08:41',
      'in 3 min',
      'at work 09:09',
    ]);
    expect(says(at('08:55', { phase: 'aboard', bound: 'home' }))).toEqual([
      'Wednesday',
      'Home at 09:09',
      'in 14 min',
      'towards Aldgate',
    ]);
  });

  it('says when it takes far longer, and when there is no train', () => {
    expect(says(at('08:15', { longer_min: 15 }))).toContain('!15 min longer than usual');
    expect(says(at('08:15', { catches: [] }))).toEqual(['Wednesday', 'TfL has no trains', 'from Example Park for hours']);
  });

  it('gives way to a booked train only when that is near', () => {
    const evening = (local: string, utc: string) => [
      leg({ name: 'TGV 1', starts: when({ local, zone: PARIS, utc }), trip: { id: 'x', title: 'Lille' } }),
    ];
    expect(at('08:15', {}, evening('2030-03-06T19:00', '2030-03-06T18:00:00Z')).title).toBe('Wednesday');
    expect(at('08:15', {}, evening('2030-03-06T12:00', '2030-03-06T11:00:00Z')).title).toBe('Lille');
    expect(at('08:15', {}, TRIP).commute).not.toBeNull();
    // An evening out is hours of its own: the way home may come first.
    const out = (utc: string) => [{ ...concert, starts: when({ local: utc.slice(0, 16), zone: LONDON, utc }) }];
    expect(at('08:15', {}, out('2030-03-06T11:00:00Z')).title).toBe('Wednesday');
    expect(at('08:15', {}, out('2030-03-06T10:00:00Z')).title).toBe('The Example Players');
  });
});

describe('with nothing to say', () => {
  it('is only the app’s name', () => {
    expect(says(moment('2030-03-06T08:15:00Z', []))).toEqual(['Travel']);
    expect(says(moment('2030-03-20T08:15:00Z', TRIP))).toEqual(['Travel']);
  });

  it('has a booking with no hour as its whole day’s', () => {
    const from = place('Lisbon', 'Lisbon');
    const pass = leg({ kind: 'flight', name: 'XX 1337', from, starts: when({ local: '2030-03-10' }) });
    const m = moment('2030-03-10T18:15:00Z', [hotel, pass]);
    expect(says(m)).toEqual(['Strasbourg', 'XX 1337 leaves today', 'from Lisbon']);
    expect(m.day).toBe('2030-03-10');
    const doors = { ...concert, starts: when({ local: '2030-02-21' }), ends: when() };
    expect(says(moment('2030-02-21T18:15:00Z', [doors]))).toEqual([
      'The Example Players',
      'The Example Players today',
      'Example Hall',
    ]);
    // A bed for tonight, and no way there booked.
    expect(says(moment('2030-03-08T08:15:00Z', [hotel]))).toEqual(['Strasbourg', 'In Strasbourg until Sunday']);
  });

  it('names a country as one does', () => {
    const inn = { ...hotel, trip: { id: 'us', title: 'United States' } };
    expect(says(moment('2030-03-09T08:15:00Z', [inn]))[1]).toBe('In the United States until tomorrow');
  });
});
