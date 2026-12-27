// Invented bookings for the specs: two days in Strasbourg from London, by way
// of Paris, with a hotel between.
import { Call, Commute, Leave, Leg, Place, Status, When } from '../models';

export const LONDON = 'Europe/London';
export const PARIS = 'Europe/Paris';

export const when = (p: Partial<When> = {}): When => ({ local: null, zone: null, utc: null, ...p });
/** A wall time in a zone, as a booking gives it: `utc` is the same instant. */
export const at = (local: string, zone: string, utc: string): When => ({ local, zone, utc });

export function leg(p: Partial<Leg> = {}): Leg {
  const utc = p.starts?.utc;
  return {
    kind: 'train',
    reference: null,
    provider: null,
    name: null,
    from: null,
    to: null,
    starts: when(),
    ends: when(),
    seat: null,
    ticket: null,
    tickets: [],
    cancelled: false,
    arrive_by: when(),
    // Nothing advised: the server's answer is the departure.
    be_there: utc ? { utc, source: 'departure', says: null, gates: null } : null,
    leave: null,
    here_until: null,
    walk: null,
    change: null,
    home_way: null,
    messages: [],
    status: null,
    trip: { id: '2030-03-08', title: 'Strasbourg' },
    ...p,
  };
}

export const place = (name: string, town: string | null, lat?: number, lon?: number): Place => ({
  name,
  town,
  country: null,
  geo: lat !== undefined && lon !== undefined ? { lat, lon } : null,
});

export const ST_PANCRAS = place('London St Pancras Int’l', 'London', 51.53, -0.12528);
export const NORD = place('Paris Gare du Nord', 'Paris', 48.8809, 2.3553);
export const EST = place('Paris Est', 'Paris', 48.8768, 2.3591);
export const LYON = place('Paris Gare de Lyon', 'Paris', 48.8443, 2.3744);
export const STRASBOURG = place('Strasbourg', 'Strasbourg');

/** Friday: out at 10:31, in Paris at 13:49 there, and on at 15:55. */
export const eurostar = leg({
  reference: 'TESTES',
  provider: 'Eurostar',
  name: 'Eurostar 9014',
  from: ST_PANCRAS,
  to: NORD,
  starts: at('2030-03-08T10:31', LONDON, '2030-03-08T10:31:00Z'),
  ends: at('2030-03-08T13:49', PARIS, '2030-03-08T12:49:00Z'),
  seat: 'Coach 4, seat 32',
  be_there: { utc: '2030-03-08T09:01:00Z', source: 'operator', says: null, gates: '2030-03-08T10:01:00Z' },
});
export const tgv = leg({
  reference: 'TESTTG',
  provider: 'SNCF',
  name: 'TGV 9575',
  from: EST,
  to: STRASBOURG,
  starts: at('2030-03-08T15:55', PARIS, '2030-03-08T14:55:00Z'),
  ends: at('2030-03-08T17:42', PARIS, '2030-03-08T16:42:00Z'),
  seat: 'Coach 12, seat 61',
  be_there: { utc: '2030-03-08T14:45:00Z', source: 'rule', says: 'Doors close ten minutes before', gates: null },
  walk: { from: 'Paris Gare du Nord', minutes: 11, metres: 780, via: ['Rue d’Alsace'], stairs: true, line: [] },
  change: { spare: 100, missed: false },
});
/** The same after a Eurostar `minutes` late. */
export const tgvAfter = (minutes: number): Leg => ({ ...tgv, change: { spare: 100 - minutes, missed: minutes > 110 } });
/** Or on from a station too far to walk to: the RER D at 15:29 there is the
 *  last that is in time. */
export const tgvSouth = leg({
  ...tgv,
  name: 'TGV 6619',
  from: LYON,
  to: place('Lyon Part Dieu', 'Lyon'),
  walk: null,
  change: { spare: 92, missed: false },
  leave: {
    at: '2030-03-08T14:26:00Z',
    arrives: '2030-03-08T14:41:00Z',
    ride: { line: 'RER D', from: 'Gare du Nord', at: '2030-03-08T14:29:00Z' },
    then: [],
    by_car: '2030-03-08T14:33:00Z',
    car_arrives: '2030-03-08T14:45:00Z',
    until: null,
    planned_at: '2030-03-08T08:00:00Z',
    position_at: '2030-03-08T08:00:00Z',
  },
});
export const hotel = leg({
  kind: 'lodging',
  reference: 'TESTHO',
  name: 'Hôtel Exemple',
  to: place('1 Rue Exemple, Strasbourg', null),
  starts: when({ local: '2030-03-08T15:00' }),
  ends: when({ local: '2030-03-10T11:00' }),
  be_there: null,
});
/** Sunday: back at 12:46 and 17:13. */
export const tgvBack = leg({
  reference: 'TESTTG',
  provider: 'SNCF',
  name: 'TGV 9578',
  from: STRASBOURG,
  to: EST,
  starts: at('2030-03-10T12:46', PARIS, '2030-03-10T11:46:00Z'),
  ends: at('2030-03-10T14:34', PARIS, '2030-03-10T13:34:00Z'),
});
export const eurostarBack = leg({
  reference: 'TESTES',
  provider: 'Eurostar',
  name: 'Eurostar 9045',
  from: NORD,
  to: ST_PANCRAS,
  starts: at('2030-03-10T17:13', PARIS, '2030-03-10T16:13:00Z'),
  ends: at('2030-03-10T18:32', LONDON, '2030-03-10T18:32:00Z'),
  be_there: { utc: '2030-03-10T14:58:00Z', source: 'operator', says: null, gates: '2030-03-10T15:43:00Z' },
  walk: { from: 'Paris Est', minutes: 11, metres: 734, via: ['Rue d’Alsace'], stairs: true, line: [] },
  change: { spare: 68, missed: false },
});
export const TRIP = [eurostar, tgv, hotel, tgvBack, eurostarBack];

/** A flight to Rome, two hours of Geneva Airport before it. */
export const flight = leg({
  kind: 'flight',
  reference: 'TESTLX',
  provider: 'SWISS',
  name: 'LX 9999',
  from: place('Geneva Airport', 'Geneva', 46.2381, 6.109),
  to: place('Rome–Fiumicino Leonardo da Vinci', 'Rome', 41.8045, 12.252),
  starts: at('2030-04-05T12:10', 'Europe/Zurich', '2030-04-05T10:10:00Z'),
  ends: at('2030-04-05T13:40', 'Europe/Rome', '2030-04-05T11:40:00Z'),
  seat: 'Seat 14C',
  be_there: {
    utc: '2030-04-05T08:10:00Z',
    source: 'rule',
    says: 'SWISS’s usual for a short flight',
    gates: '2030-04-05T09:55:00Z',
  },
  trip: { id: '2030-04-05', title: 'Rome' },
});

export const concert = leg({
  kind: 'event',
  name: 'The Example Players',
  to: place('Example Hall', null),
  starts: at('2030-02-21T19:30', LONDON, '2030-02-21T19:30:00Z'),
  ends: at('2030-02-21T22:00', LONDON, '2030-02-21T22:00:00Z'),
  trip: { id: '2030-02-21', title: 'The Example Players' },
});

/** One end of a train: timetabled, expected, and its platform. */
export const call = (scheduled: string, expected: string | null, track: string | null = null, was = track): Call => ({
  scheduled,
  expected,
  track,
  scheduled_track: was,
  cancelled: false,
});

/** A look-up by the server, live. */
export const looked = (checked_at: string, departure: Call | null, arrival: Call | null): Status => ({
  source: 'Transitous',
  checked_at,
  departure,
  arrival,
  cancelled: false,
  real_time: true,
});

/** The Eurostar, `minutes` late at both ends. */
export function lateBy(minutes: number): Leg {
  const later = (utc: string) => new Date(Date.parse(utc) + minutes * 60_000).toISOString();
  const [leaves, arrives] = ['2030-03-08T10:31:00Z', '2030-03-08T12:49:00Z'];
  return {
    ...eurostar,
    status: looked('2030-03-08T10:20:00Z', call(leaves, later(leaves)), call(arrives, later(arrives), '5')),
  };
}

/** To the Eurostar from home: the Metropolitan at 08:21. */
export const toStation: Leave = {
  at: '2030-03-08T08:06:00Z',
  arrives: '2030-03-08T08:51:00Z',
  ride: { line: 'Metropolitan', from: 'Example Park', at: '2030-03-08T08:21:00Z' },
  then: [],
  by_car: '2030-03-08T08:14:00Z',
  car_arrives: '2030-03-08T08:52:00Z',
  until: null,
  planned_at: '2030-03-08T07:40:00Z',
  position_at: '2030-03-08T07:39:00Z',
};

/** Home from the Eurostar on Sunday evening. */
export const toHome: Leave = {
  at: '2030-03-10T18:44:00Z',
  arrives: '2030-03-10T19:31:00Z',
  ride: { line: 'Metropolitan', from: 'Example Cross', at: '2030-03-10T18:55:00Z' },
  then: ['Bus 182'],
  by_car: '2030-03-10T18:44:00Z',
  car_arrives: '2030-03-10T19:22:00Z',
  until: '2030-03-10T21:32:00Z',
  planned_at: '2030-03-10T18:40:00Z',
  position_at: '2030-03-10T18:39:00Z',
};

/** A Wednesday morning's commute, all well. */
export const commute: Commute = {
  bound: 'work',
  phase: 'start',
  station: 'Example Park',
  walk: { median_min: 12, p80_min: 14, n: 48, source: 'health' },
  catches: [
    {
      line: 'Metropolitan',
      towards: 'Aldgate',
      leave_by: '2030-03-06T08:27:00Z',
      departs: '2030-03-06T08:41:00Z',
      arrives: '2030-03-06T09:09:00Z',
      changes: 0,
      live: true,
    },
    {
      line: 'Jubilee',
      towards: null,
      leave_by: '2030-03-06T08:35:00Z',
      departs: '2030-03-06T08:49:00Z',
      arrives: '2030-03-06T09:21:00Z',
      changes: 1,
      live: true,
    },
  ],
  troubles: [],
  longer_min: null,
  planned_at: '2030-03-06T08:14:00Z',
};
