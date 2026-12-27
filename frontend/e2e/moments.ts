// Every moment the home screen has, on invented bookings: what the server
// answers, when, and what the screen then says.
import type { Commute, Leg } from '../src/app/models';
import {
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
  tgvBack,
  tgvSouth,
  toHome,
  toStation,
  when,
} from '../src/app/testing/bookings';

export interface Moment {
  time: string;
  legs: Leg[];
  commute?: Commute;
  /** What the screen says, among the rest. */
  says: string[];
}

const LONG_STATION = 'Saint-Germain-en-Laye Grande Ceinture (Gare routière, quai 4)';
const UNBROKEN = 'ICExxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx';

const ticket = { format: 'aztec', payload: 'TESTTICKET0001', binary: false } as const;
/** The trip with a ticket on each train. */
export const TICKETED = TRIP.map((l) => (l.kind === 'train' ? { ...l, tickets: [ticket], messages: [1] } : l));
const [out, on, , back] = TICKETED;

const last = (l: Partial<Leg>) => [...TICKETED.slice(0, -1), { ...eurostarBack, ...l }];
const past = (id: string, title: string, l: Partial<Leg>) => leg({ ...l, trip: { id, title } });

/** Names as long as they come, a zone and a city as long as they come, a train
 *  late on another platform, a hotel, a cancelled flight, and no date at all. */
export const LONG: Leg[] = [
  { ...lateBy(12), to: { ...eurostar.to!, name: LONG_STATION } },
  {
    ...on,
    name: UNBROKEN,
    from: place(LONG_STATION, 'Paris'),
    to: place(LONG_STATION, 'Strasbourg'),
    ticket: 'Flex Première Échange et Remboursement Sans Frais Jusqu’au Départ',
    starts: { ...tgv.starts, zone: 'America/Argentina/ComodRivadavia' },
    status: looked(
      '2030-03-08T14:30:00Z',
      call('2030-03-08T14:55:00Z', '2030-03-08T15:40:00Z', '10', '9'),
      call('2030-03-08T16:42:00Z', '2030-03-08T17:42:00Z'),
    ),
  },
  { ...hotel, name: `Hotel ${LONG_STATION}`, to: place(LONG_STATION, null) },
  leg({
    kind: 'flight',
    name: `LX ${UNBROKEN}`,
    cancelled: true,
    from: place(LONG_STATION, 'Zürich'),
    to: place('Zürich', 'Zürich'),
    starts: when({ local: '2030-03-10T07:05' }),
  }),
  leg({ kind: 'ticket', name: `City Single Ticket ${UNBROKEN}`, tickets: [ticket], trip: null }),
  past('2029-05-01', `${LONG_STATION} ${UNBROKEN}`, { starts: when({ local: '2029-05-01' }), ends: when({ local: '2029-05-09' }) }),
];

const trouble = { line: 'Metropolitan', status: 'Part Suspended', serious: true, yours: true };
const REASON =
  'Metropolitan Line: No service between Far Hill and Farther Junction due to a faulty train. GOOD SERVICE on the rest of the line.';
const morning = (time: string, c: Partial<Commute>, says: string[]): Moment => ({
  time: `2030-03-06T${time}:00Z`,
  legs: TICKETED,
  commute: { ...commute, ...c },
  says,
});

export const MOMENTS: Record<string, Moment> = {
  'nothing booked': {
    time: '2030-03-06T08:15:00Z',
    legs: [past('2029-05-01', 'Venice', { starts: when({ local: '2029-05-01' }), ends: when({ local: '2029-05-09' }) })],
    says: ['Nothing booked', 'Past trips', 'Venice', '1–9 May 2029'],
  },
  'a trip ahead': { time: '2030-03-02T10:00:00Z', legs: TICKETED, says: ['Next trip in', '6 days', 'Strasbourg'] },
  'the commute': morning('08:15', {}, ['Leave by', '08:27', '14 min', 'Or leave', 'Your lines are running well', 'Friday to Sunday']),
  'the commute, leaving now': morning('08:28', {}, ['Leave', 'now', 'for the 08:41']),
  'the commute, on the way': morning('08:32', { phase: 'way' }, ['You’ll catch the Metropolitan at', '08:41', 'Or take the']),
  'the commute, at the station': morning('08:38', { phase: 'station' }, ['Metropolitan towards Aldgate', '08:41', 'in 3 min']),
  'the commute, on the train': morning('08:55', { phase: 'aboard' }, ['At work at', '09:09', 'in 14 min']),
  'the commute in trouble': morning(
    '08:15',
    { longer_min: 15, troubles: [{ ...trouble, reason: REASON }, { line: 'Jubilee', status: 'Minor Delays', reason: null, serious: false, yours: false }] },
    ['15 min longer than usual', 'Metropolitan: part suspended', 'Jubilee: minor delays, but not on your stretch'],
  ),
  'the commute by timetable, its lines unknown': morning(
    '08:15',
    { troubles: null, catches: commute.catches.map((c) => ({ ...c, live: false })) },
    ['By the timetable', 'TfL’s line status is not available'],
  ),
  'no train to work': morning('08:15', { catches: [], troubles: [{ ...trouble, reason: null }] }, ['no trains', 'from Example Park']),
  'the evening before': {
    time: '2030-03-07T19:00:00Z',
    legs: [{ ...out, leave: toStation }, ...TICKETED.slice(1)],
    says: ['Leave tomorrow about', '08:06', 'by car 08:14', 'Paris time'],
  },
  'setting off': {
    time: '2030-03-08T07:44:00Z',
    legs: [{ ...out, leave: toStation }, ...TICKETED.slice(1)],
    says: ['Leave at', '08:06', 'in 22 min', 'from Example Park', '1 h 40 to spare', 'Hôtel Exemple'],
  },
  'at the station': {
    time: '2030-03-08T09:12:00Z',
    legs: [{ ...out, here_until: '2030-03-08T10:31:00Z' }, ...TICKETED.slice(1)],
    says: ['London St Pancras', 'Gates close', '10:01', 'leaves 10:31', 'Coach', 'Seat', '9014'],
  },
  'on board': {
    time: '2030-03-08T11:40:00Z',
    legs: [{ ...lateBy(12), tickets: [ticket] }, { ...on, change: { spare: 88, missed: false } }, hotel, back],
    says: [
      'Eurostar 9014',
      'In Paris at',
      '14:01',
      'Paris time',
      '12 min late',
      'You’ll make your next train',
      '1 h 28 to spare after walking 11 min to Paris Est',
      'Coach 4, seat 32',
    ],
  },
  'on board, the next train across town': {
    time: '2030-03-08T11:40:00Z',
    legs: [out, { ...tgvSouth, tickets: [ticket] }],
    says: [
      'You’ll make your next train',
      '1 h 32 to spare before RER D at 15:29 to Paris Gare de Lyon',
      'RER D',
      'leave at 15:26',
      'be there by 15:45',
    ],
  },
  'on board, too late to cross town': {
    time: '2030-03-08T13:00:00Z',
    legs: [{ ...lateBy(97), tickets: [ticket] }, { ...tgvSouth, change: { spare: -5, missed: false } }],
    says: ['You may miss your next train', '5 min too late for RER D at 15:29 to Paris Gare de Lyon'],
  },
  'on board, too late for the next train': {
    time: '2030-03-08T13:00:00Z',
    legs: [{ ...lateBy(112), tickets: [ticket] }, { ...on, change: { spare: -12, missed: true } }, hotel, back],
    says: ['15:41', '1 h 52 late', 'You’ll probably miss your next train', '12 min short after walking'],
  },
  'between trains': {
    time: '2030-03-08T13:10:00Z',
    legs: [out, { ...on, walk: { ...tgv.walk!, line: [[48.8809, 2.3553], [48.8795, 2.3568], [48.878, 2.357], [48.8768, 2.3591]] } }, hotel, back],
    says: ['Be at Paris Est by', '15:45', '11 min walk', 'by Rue d’Alsace, with stairs'],
  },
  'between trains, across town': {
    time: '2030-03-08T13:10:00Z',
    legs: [out, { ...tgvSouth, tickets: [ticket] }],
    says: ['Leave at', '15:26', 'by car 15:33', 'RER D', 'Paris Gare de Lyon'],
  },
  'the next train cancelled': {
    time: '2030-03-08T07:44:00Z',
    legs: [out, { ...on, status: { ...looked('2030-03-08T07:42:00Z', null, null), cancelled: true } }, hotel, back],
    says: ['TGV 9575 at 15:55 is cancelled'],
  },
  'arrived, for days': { time: '2030-03-08T18:00:00Z', legs: TICKETED, says: ['In Strasbourg until', 'Sunday', 'TGV 9578 at 12:46', 'check in from 15:00'] },
  'at the airport, the flight late': {
    time: '2030-04-05T08:15:00Z',
    legs: [
      {
        ...flight,
        tickets: [ticket],
        status: {
          ...looked('2030-04-05T08:00:00Z', call('2030-04-05T10:10:00Z', '2030-04-05T11:00:00Z'), call('2030-04-05T11:40:00Z', '2030-04-05T12:25:00Z')),
          source: 'SWISS email',
        },
      },
    ],
    says: ['Geneva Airport', 'Gate closes', '11:55', 'leaves 13:00', '50 min late', 'Rome–Fiumicino Leonardo da Vinci', '14:25'],
  },
  'going home': { time: '2030-03-10T18:40:00Z', legs: last({ home_way: toHome }), says: ['Home by', '19:31', 'by car 19:22', 'Metropolitan, then Bus 182'] },
  'a concert': { time: '2030-02-21T18:45:00Z', legs: [concert, tgvBack], says: ['Example Hall', 'Starts at', '19:30', 'hold no ticket code'] },
  'long names, on board': { time: '2030-03-08T11:40:00Z', legs: LONG, says: ['Without a date', 'platform 5'] },
  'long names, a trip ahead': { time: '2030-03-02T10:00:00Z', legs: LONG, says: ['6 days'] },
};
