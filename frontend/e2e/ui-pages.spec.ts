import { expect, test, type Page } from '@playwright/test';
import {
  expectBackClosesOverlay,
  expectCleanLayout,
  expectRecoversFromMissingBundle,
  expectViewportIsPhone,
} from '@xinutec/ui-harness';
import { routesFrom, screens } from '@xinutec/ui-harness/routes';

import type { AlertsStatus, GmailStatus, Commute, Leave, Leg, Pdf, SavedPlace, Unread, When } from '../src/app/models';

/**
 * Phone-width layout checks for travel (412px). Every screen: no text
 * collisions, nothing spilling past the viewport. The backend is mocked with
 * busy fixtures — long station names, a train name written as one unbreakable
 * token, a fare name that runs on — so each screen renders at its fullest.
 * Everything here is invented.
 */

const LONG_STATION = 'Saint-Germain-en-Laye Grande Ceinture (Gare routière, quai 4)';
const UNBROKEN = 'ICExxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx';

const w = (p: Partial<When>): When => ({ local: null, zone: null, utc: null, ...p });

// As the server sends it: with nothing advised, be there at the departure.
const leg = (p: Partial<Leg>): Leg => ({
  be_there: p.starts?.utc ? { utc: p.starts.utc, source: 'departure', says: null, gates: null } : null,
  kind: 'train',
  reference: 'TESTAA',
  provider: null,
  name: null,
  from: null,
  to: null,
  starts: w({}),
  ends: w({}),
  seat: null,
  ticket: null,
  tickets: [],
  cancelled: false,
  arrive_by: w({}),
  leave: null,
  here_until: null,
  walk: null,
  home_way: null,
  messages: [1],
  status: null,
  ...p,
});

// Far ahead, so they are "upcoming" whatever day the suite runs.
const LEGS: Leg[] = [
  leg({
    provider: 'Eurostar',
    reference: 'TESTEU',
    from: { name: 'London St Pancras Int’l', country: 'GB', geo: { lat: 51.53, lon: -0.12528 } },
    to: { name: 'Paris Gare du Nord', country: 'FR', geo: null },
    starts: w({ local: '2099-03-07T11:31', zone: 'Europe/London', utc: '2099-03-07T11:31:00Z' }),
    ends: w({ local: '2099-03-07T14:51', zone: 'Europe/Paris', utc: '2099-03-07T13:51:00Z' }),
    seat: 'Coach 1, seat 58',
    ticket: 'Eurostar Plus',
    be_there: {
      utc: '2099-03-07T10:16:00Z',
      source: 'rule',
      says: 'Eurostar’s usual from London',
      gates: '2099-03-07T11:01:00Z',
    },
  }),
  leg({
    name: 'TGV INOUI 9999',
    from: { name: 'Paris Gare de l’Est', country: 'FR', geo: null },
    to: { name: LONG_STATION, country: 'FR', geo: null },
    starts: w({
      local: '2099-03-07T15:55',
      zone: 'America/Argentina/ComodRivadavia',
      utc: '2099-03-07T14:55:00Z',
    }),
    ends: w({ local: '2099-03-07T18:34', zone: 'Europe/Berlin', utc: '2099-03-07T17:34:00Z' }),
    seat: 'Coach 12, seat 248',
    ticket: 'Flex Première Échange et Remboursement Sans Frais Jusqu’au Départ',
    provider: 'SNCF Voyageurs',
    // Running late, on a changed platform at the far end.
    status: {
      source: 'Transitous',
      checked_at: '2099-03-07T14:30:00Z',
      departure: {
        scheduled: '2099-03-07T14:55:00Z',
        expected: '2099-03-07T15:40:00Z',
        track: null,
        scheduled_track: null,
        cancelled: false,
      },
      arrival: {
        scheduled: '2099-03-07T17:34:00Z',
        expected: '2099-03-07T18:34:00Z',
        track: '10',
        scheduled_track: '9',
        cancelled: false,
      },
      cancelled: false,
      real_time: true,
    },
  }),
  leg({
    name: UNBROKEN,
    reference: '000000000001',
    from: { name: 'Karlsruhe Hbf', country: 'DE', geo: null },
    to: { name: 'Paris Est', country: 'FR', geo: null },
    starts: w({ local: '2099-03-10T12:08', utc: '2099-03-10T11:08:00Z' }),
    ends: w({ utc: '2099-03-10T13:51:00Z' }),
    seat: 'Coach 28, seat 21',
    // Two codes, so the sheet pages; invented bytes the size of a real one.
    tickets: [
      { format: 'aztec', payload: btoa('#UT01TEST'.padEnd(330, '\u00a7')), binary: true },
      { format: 'pdf417', payload: 'TEST ' + '1234567890 '.repeat(15), binary: false },
    ],
  }),
  leg({
    kind: 'lodging',
    name: 'Hotel ' + LONG_STATION,
    reference: null,
    to: { name: LONG_STATION, country: 'DE', geo: null },
    starts: w({ local: '2099-03-07' }),
    ends: w({ local: '2099-03-10' }),
  }),
  leg({
    // Cancelled, and a city ticket with no date at all: both still lay out.
    kind: 'flight',
    name: 'LX ' + UNBROKEN,
    cancelled: true,
    from: { name: LONG_STATION, country: 'CH', geo: null },
    to: { name: 'Zürich', country: 'CH', geo: null },
    starts: w({ local: '2099-03-11T07:05', zone: 'Europe/Zurich' }),
  }),
  leg({ kind: 'ticket', name: 'City Single Ticket', reference: null }),
  leg({
    name: 'Eurostar 9000',
    from: { name: 'London St Pancras', country: 'GB', geo: null },
    to: { name: 'Paris Gare du Nord', country: 'FR', geo: null },
    starts: w({ local: '2000-01-01T08:01', zone: 'Europe/London' }),
    ends: w({ local: '2000-01-01T11:20', zone: 'Europe/Paris' }),
  }),
];

const STATUS = {
  linked: true,
  last_sync_at: '2026-11-26T14:00:00Z',
  last_error: null,
  messages: 12_345,
  syncing: null,
} satisfies GmailStatus;

const UNREAD: Unread[] = [
  {
    id: 1,
    gmail_id: '18c0ffee',
    received_at: '2026-11-26T14:00:00Z',
    sender: 'Example Rail <no-reply-very-long-address-for-testing@notifications.rail.example>',
    subject: 'Your journey ' + UNBROKEN + ' has a new platform and a reminder to bring your ID',
    error: null,
  },
  {
    id: 2,
    gmail_id: '18c0ffef',
    received_at: '2026-11-25T09:00:00Z',
    sender: 'Example Air <a@air.example>',
    subject: 'Boarding pass',
    error: 'the extractor exited exit status: 1: ' + UNBROKEN,
  },
];

const ALERTS = { sends: true, subscribe: 'https://alerts.example/travel' } satisfies AlertsStatus;

async function mockApi(
  page: Page,
  status: GmailStatus = STATUS,
  alerts: AlertsStatus = ALERTS,
): Promise<void> {
  await page.route('**/api/gmail', (r) => r.fulfill({ json: status }));
  await page.route('**/api/alerts', (r) => r.fulfill({ json: alerts }));
  await page.route('**/api/saved/*', (r) => r.fulfill({ json: null satisfies SavedPlace | null }));
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: LEGS }));
  await page.route('**/api/commute', (r) => r.fulfill({ json: null satisfies Commute | null }));
  await page.route('**/api/unread', (r) => r.fulfill({ json: UNREAD }));
}

/** Every screen in the route table (`routes.json`), not only those a test opens. */
for (const { route, url } of screens(routesFrom('e2e/routes.json'), {})) {
  test(`${route} lays out cleanly @ phone width`, async ({ page }, testInfo) => {
    await mockApi(page);
    await page.goto(url);
    await page.waitForLoadState('networkidle');
    await expectCleanLayout(page, testInfo);
  });
}

test('the suite really runs at phone geometry', async ({ page }) => {
  await mockApi(page);
  await page.goto('/');
  await expectViewportIsPhone(page);
});

// A service worker can serve an index naming a bundle a later deploy removed, and
// the app's own update handling is inside that bundle. The recovery is inline in
// `src/index.html`; this is the check that it is there and works.
test('a bundle a deploy removed reloads into the app, not a blank screen', async ({ page }) => {
  await mockApi(page);
  await expectRecoversFromMissingBundle(page, '/', 'text=TGV INOUI 9999');
});

test('trips — a stay says when to check in and out, by day when no time is given', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/');
  const stay = page.locator('.leg', { hasText: 'Check-in' }).first();
  await expect(stay).toContainText('Check-out');
  await expect(stay.locator('.stop .place').first()).not.toBeEmpty();
  await stay.evaluate((e) => e.scrollIntoView({ block: 'center' }));
  await stay.screenshot({ path: testInfo.outputPath('stay.png') });
});

test('trips — long names, a zone city, a stay and a past trip fit @ phone width', async ({
  page,
}, testInfo) => {
  await mockApi(page);
  await page.goto('/');
  await page.getByText('ComodRivadavia time').waitFor();
  await page.getByText('Cancelled').waitFor();
  await page.getByText('Date unknown').waitFor();
  await page.getByRole('button', { name: 'Show past trips' }).click();
  await page.getByText('Eurostar 9000').waitFor();
  await expectCleanLayout(page, testInfo);
});

test('not understood — long subjects and a failed read fit @ phone width', async ({
  page,
}, testInfo) => {
  await mockApi(page);
  await page.goto('/unread');
  // Grouped by sender and collapsed: open both, so the long lines are measured.
  await page.getByText('rail.example', { exact: true }).click();
  await page.getByText('air.example', { exact: true }).click();
  await page.getByText('Boarding pass').waitFor();
  await expectCleanLayout(page, testInfo);
});

test('settings — a read in progress lays out cleanly @ phone width', async ({
  page,
}, testInfo) => {
  await mockApi(page, { ...STATUS, syncing: { done: 123, total: 618 } });
  await page.goto('/settings');
  await page.getByText('123 of 618').waitFor();
  await expectCleanLayout(page, testInfo);
});

test('settings — not linked says so @ phone width', async ({ page }, testInfo) => {
  await mockApi(page, { ...STATUS, linked: false, last_sync_at: null, messages: 0 });
  await page.goto('/settings');
  await page.getByText('reads no Gmail for you').waitFor();
  await expectCleanLayout(page, testInfo);
});

test('settings — alerts point at the topic to subscribe to @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/settings');
  const open = page.getByRole('link', { name: 'Open in ntfy' });
  await expect(open).toHaveAttribute('href', ALERTS.subscribe);
  await page.screenshot({ path: testInfo.outputPath('alerts.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
});

/** One of the owner's places, as the server keeps it: GET reads, PUT sets. */
async function mockSaved(page: Page, which: 'home' | 'work', start: SavedPlace | null) {
  const kept = { place: start };
  await page.route(`**/api/saved/${which}`, async (r) => {
    if (r.request().method() === 'PUT') {
      kept.place = r.request().postDataJSON() as SavedPlace;
      return r.fulfill({ status: 204 });
    }
    return r.fulfill({ json: kept.place satisfies SavedPlace | null });
  });
  return kept;
}

const card = (page: Page, which: 'home' | 'work') => page.locator(`app-saved-place-card[which="${which}"]`);

test('settings — work is searched, picked and shown @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  const work = await mockSaved(page, 'work', null);
  const office = { label: '2 Example Square, Camden, Greater London', lat: 51.54, lon: -0.14 } satisfies SavedPlace;
  await page.route('**/api/places?*', (r) =>
    r.fulfill({ json: [office, { ...office, label: '2 Example Square, Leeds' }] satisfies SavedPlace[] }),
  );
  await page.goto('/settings');
  const w = card(page, 'work');
  await w.getByLabel('Address').fill('2 Example Square');
  await w.getByRole('button', { name: 'Search' }).click();
  await page.screenshot({ path: testInfo.outputPath('work-search.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
  await w.getByRole('button', { name: office.label }).click();
  await expect(w.getByText(office.label)).toBeVisible();
  await expect(w.getByRole('button', { name: 'Change' })).toBeVisible();
  expect(work.place).toEqual(office);
  // Home was not touched, and still asks to be set.
  await expect(card(page, 'home').getByLabel('Address')).toBeVisible();
});

test('settings — home can be set to where the phone is now', async ({ page }) => {
  await mockApi(page);
  const home = await mockSaved(page, 'home', null);
  const pinned = { label: 'Example Road, Brent', lat: 51.55, lon: -0.29 } satisfies SavedPlace;
  await page.route('**/api/pin/home', (r) => {
    home.place = pinned;
    return r.fulfill({ json: pinned satisfies SavedPlace });
  });
  await page.goto('/settings');
  await card(page, 'home').getByRole('button', { name: 'Set to where I am now' }).click();
  await expect(card(page, 'home').getByText('Example Road, Brent')).toBeVisible();
});

test('settings — home and work, both set, are shown @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await mockSaved(page, 'home', { label: 'Example Road, Brent', lat: 51.55, lon: -0.29 });
  await mockSaved(page, 'work', { label: '2 Example Square, Camden', lat: 51.54, lon: -0.14 });
  await page.goto('/settings');
  await expect(card(page, 'work').getByText('Weekday commutes are planned between here and home.')).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath('home-and-work.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
});

test('settings — a place can be renamed, its position kept', async ({ page }) => {
  await mockApi(page);
  const home = await mockSaved(page, 'home', { label: 'Example Road, Brent', lat: 51.55, lon: -0.29 });
  await page.goto('/settings');
  const h = card(page, 'home');
  await h.getByRole('button', { name: 'Rename' }).click();
  await h.getByLabel('Name').fill('59 Example Road');
  await h.getByRole('button', { name: 'Save' }).click();
  await expect(h.getByText('59 Example Road')).toBeVisible();
  expect(home.place).toEqual({ label: '59 Example Road', lat: 51.55, lon: -0.29 });
});

test('settings — no alerts says so @ phone width', async ({ page }, testInfo) => {
  await mockApi(page, STATUS, { sends: false, subscribe: null });
  await page.goto('/settings');
  await page.getByText('sends you no alerts').waitFor();
  await expectCleanLayout(page, testInfo);
});

// A failed load is an error with a way back, never "nothing booked": the two
// look alike to a reader, and only one of them is true.
test('trips — a failed load says so, not "nothing booked", and Retry recovers', async ({
  page,
}) => {
  await mockApi(page);
  let fail = true;
  await page.route('**/api/itinerary', (r) =>
    fail ? r.fulfill({ status: 500, body: 'internal error' }) : r.fulfill({ json: LEGS }),
  );
  await page.goto('/');
  await page.getByText('Could not load your trips.').waitFor();
  await expect(page.getByText('Nothing booked ahead.')).toHaveCount(0);
  fail = false;
  await page.getByRole('button', { name: 'Retry' }).click();
  await page.locator('.leg .name', { hasText: 'TGV INOUI 9999' }).waitFor();
  await expect(page.getByText('Could not load your trips.')).toHaveCount(0);
});

test('trips — the next train says where to be by when, and a day shows its change', async ({
  page,
}, testInfo) => {
  await mockApi(page);
  await page.goto('/');
  await page.getByText('Be at').waitFor();
  await expect(page.locator('app-next-up')).toContainText('London St Pancras Int’l');
  await expect(page.locator('app-day-strip').first()).toContainText('1 h 49 to change');
  // Whether it fits: the onward train asks nothing, so its departure decides.
  await expect(page.locator('app-day-strip .fit').first()).toContainText('to spare · TGV INOUI 9999 is booked to leave at');
  await expect(page.locator('app-day-strip').first()).toContainText(
    'Paris Gare du Nord → Paris Gare de l’Est',
  );
  await expectCleanLayout(page, testInfo);
});

// Location stays on the phone; without it the card asks you to be there, with
// it (at the station) the card knows you are.
// Online, the server decides where you are (OwnTracks): the card follows it.
test('trips — at the station, the card says so and skips "be there by"', async ({ page }) => {
  await page.clock.install({ time: new Date('2099-03-07T10:20:00Z') });
  await mockApi(page);
  const there: Leg[] = LEGS.map((l, i) => (i === 0 ? { ...l, here_until: '2099-03-07T10:48:00Z' } : l));
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: there }));
  await page.goto('/');
  await page.getByText('You’re at London St Pancras Int’l').waitFor();
  await expect(page.locator('app-next-up')).toContainText('Gates close at');
  await expect(page.locator('app-next-up')).not.toContainText('Be at');
});

// Online, the device's own location does not count: a Mac at home is not
// where you are.
test('trips — online, the device’s own location is not where you are', async ({ page }) => {
  await page.clock.install({ time: new Date('2099-03-07T10:00:00Z') });
  await page.context().grantPermissions(['geolocation']);
  await page.context().setGeolocation({ latitude: 51.5312, longitude: -0.1262, accuracy: 20 });
  await mockApi(page);
  await page.goto('/');
  await page.getByText('Be at').waitFor();
  await expect(page.locator('app-next-up')).not.toContainText('You’re at');
});

// Offline (the itinerary kept from before), the device in your hand stands in.
test('trips — offline, the phone’s own location says you are at the station', async ({ page }) => {
  await page.clock.install({ time: new Date('2099-03-07T10:00:00Z') });
  await page.context().grantPermissions(['geolocation']);
  await page.context().setGeolocation({ latitude: 51.5312, longitude: -0.1262, accuracy: 20 });
  await mockApi(page);
  await page.goto('/');
  await page.getByText('Be at').waitFor();
  await page.route('**/api/itinerary', (r) => r.abort());
  await page.reload();
  await page.getByText('You’re at London St Pancras Int’l').waitFor();
});

test('trips — without location, the card still asks you to be there by', async ({ page }) => {
  await page.clock.install({ time: new Date('2099-03-07T10:00:00Z') });
  await mockApi(page);
  await page.goto('/');
  await page.getByText('Be at').waitFor();
  await expect(page.locator('app-next-up')).not.toContainText('You’re at');
});

// Near the time, the server plans the way to the station from where you are.
test('trips — near the time, the card says when to leave and how', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-07T09:00:00Z') });
  await mockApi(page);
  const planned: Leg[] = LEGS.map((l, i) =>
    i === 0
      ? {
          ...l,
          leave: {
            at: '2099-03-07T09:41:00Z',
            arrives: '2099-03-07T10:12:00Z',
            ride: { line: 'Bus 390', from: 'Somewhere Very Long Road (Stop C)', at: '2099-03-07T09:44:00Z' },
            then: ['S8'],
            by_car: '2099-03-07T09:52:00Z',
            car_arrives: '2099-03-07T10:14:00Z',
            until: null,
            planned_at: '2099-03-07T08:58:00Z',
            position_at: '2099-03-07T08:57:00Z',
          },
        }
      : l,
  );
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: planned }));
  await page.goto('/');
  const card = page.locator('app-next-up');
  await expect(card.locator('.leave')).toContainText('· arrive');
  await expect(card.locator('.way')).toContainText('Bus 390 at');
  await expect(card.locator('.way')).toContainText('from Somewhere Very Long Road (Stop C), then S8');
  await expect(card.locator('.car')).toContainText('By car: leave at');
  await expect(card.locator('.car')).toContainText('· arrive');
  await card.screenshot({ path: testInfo.outputPath('leave.png') });
  await expectCleanLayout(page, testInfo);
});

// The evening before, a train nobody advised on: the card still says when to
// leave, roughly, as planned from where you are tonight.
test('trips — the evening before, the card says roughly when to leave', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-06T19:00:00Z') });
  await mockApi(page);
  const planned: Leg[] = LEGS.map((l, i) =>
    i === 0
      ? {
          ...l,
          provider: 'DB AG',
          be_there: { utc: l.starts.utc!, source: 'departure', says: null, gates: null },
          leave: {
            at: '2099-03-07T10:51:00Z',
            arrives: '2099-03-07T11:15:00Z',
            ride: { line: 'Tram 2', from: 'Marktplatz', at: '2099-03-07T10:54:00Z' },
            then: [],
            by_car: '2099-03-07T11:12:00Z',
            car_arrives: '2099-03-07T11:21:00Z',
            until: null,
            planned_at: '2099-03-06T18:58:00Z',
            position_at: '2099-03-06T18:57:00Z',
          },
        }
      : l,
  );
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: planned }));
  await page.goto('/');
  const card = page.locator('app-next-up');
  await expect(card.locator('.leave')).toContainText('Leave about');
  await expect(card.locator('.car')).toContainText('By car: leave about');
  await card.screenshot({ path: testInfo.outputPath('evening.png') });
  await expectCleanLayout(page, testInfo);
});

// The server re-checks trains every two minutes near the time; a page left
// open must not keep showing the morning's status.
test('trips — an open page asks for the itinerary again every two minutes', async ({ page }) => {
  await page.clock.install({ time: new Date('2099-03-07T09:00:00Z') });
  await mockApi(page);
  let asked = 0;
  await page.route('**/api/itinerary', (r) => {
    asked += 1;
    return r.fulfill({ json: LEGS });
  });
  await page.goto('/');
  await page.getByText('Be at').waitFor();
  expect(asked).toBe(1);
  await page.clock.runFor(61_000);
  expect(asked).toBe(1);
  await page.clock.runFor(60_000);
  await expect.poll(() => asked).toBe(2);
});

// Between two trains at two stations, the card shows the walk, kept offline.
test('trips — between trains, the card shows the walk to the next station', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-07T14:05:00Z') });
  await mockApi(page);
  const walked: Leg[] = LEGS.map((l, i) =>
    i === 1
      ? {
          ...l,
          walk: {
            from: 'Paris Gare du Nord',
            minutes: 11,
            metres: 734,
            via: ['Rue d’Alsace'],
            stairs: true,
            line: [
              [48.8809, 2.3553],
              [48.8795, 2.3568],
              [48.878, 2.357],
              [48.8768, 2.3591],
            ],
          },
        }
      : l,
  );
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: walked }));
  await page.goto('/');
  const card = page.locator('app-next-up');
  await expect(card.locator('.walk')).toContainText('Walk 11 min (734 m) from Paris Gare du Nord · via Rue d’Alsace, with stairs');
  await expect(card.locator('app-walk-sketch polyline')).toHaveCount(1);
  await card.screenshot({ path: testInfo.outputPath('walk.png') });
  await expectCleanLayout(page, testInfo);
});

// After a journey's last train, the way home, planned from where you are.
test('trips — after the last train, the card says when you will be home', async ({ page }, testInfo) => {
  // After the TGV (the day's last leg) arrives: an hour late, as expected.
  const last = LEGS[1];
  const arrived = last.status?.arrival?.expected ?? last.ends.utc!;
  await page.clock.install({ time: new Date(Date.parse(arrived) + 20 * 60_000) });
  await mockApi(page);
  const at = (min: number) => new Date(Date.parse(arrived) + min * 60_000).toISOString();
  const way = {
    at: at(20),
    arrives: at(65),
    ride: { line: 'Metropolitan', from: 'King’s Cross St. Pancras', at: at(24) },
    then: ['Bus 182'],
    by_car: at(20),
    car_arrives: at(46),
    until: at(180),
    planned_at: at(20),
    position_at: at(19),
  } satisfies Leave;
  const planned: Leg[] = LEGS.map((l, i) => (i === 1 ? { ...l, home_way: way } : l));
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: planned }));
  await page.goto('/');
  const card = page.locator('app-next-up');
  await expect(card).toContainText('On the way home');
  await expect(card).toContainText('Metropolitan at');
  await expect(card).toContainText(', then Bus 182');
  await expect(card.locator('.car')).toContainText('By car: home by');
  await card.screenshot({ path: testInfo.outputPath('home.png') });
  await expectCleanLayout(page, testInfo);
});

test('trips — today’s strip shades the day so far and its heading says the time', async ({
  page,
}, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-07T12:40:00Z') });
  await mockApi(page);
  await page.goto('/');
  await page.getByText('today ·').waitFor();
  const today = page.locator('app-day-strip').first();
  await expect(today.locator('.past')).toHaveCount(1);
  await expect(today.locator('.now')).toHaveCount(1);
  // Only today's strip.
  await expect(page.locator('app-day-strip .past')).toHaveCount(1);
  await expectCleanLayout(page, testInfo);
});

// The ticket at the gate: full screen, the code drawn on the phone, the leg's
// seat and reference under it, and a second ticket a swipe away.
test('trips — a ticket opens full screen with its code @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  // The booking email carries the trip's PDFs, each named by its booking.
  await page.route('**/api/messages/1/pdfs', (r) =>
    r.fulfill({
      json: [
        { index: 0, name: 'TESTEU_London_Ticket1.pdf', bytes: 1000 },
        { index: 1, name: '000000000001_Paris_Est_Ticket1.pdf', bytes: 1000 },
      ] satisfies Pdf[],
    }),
  );
  await page.goto('/');
  await page.getByRole('button', { name: 'Show ticket' }).click();
  const sheet = page.locator('app-ticket-sheet');
  await expect(sheet.getByRole('link', { name: 'Open the PDF' })).toHaveAttribute('href', '/api/messages/1/pdfs/1');
  // Measured once the dialog has finished fading in, not through it.
  await page.locator('.mat-mdc-dialog-container.mdc-dialog--open').waitFor();
  await expect(sheet.locator('img.code')).toHaveCount(2);
  await expect(sheet).toContainText('Coach 28, seat 21');
  await expect(sheet).toContainText('1 of 2');
  const box = await sheet.locator('img.code').first().boundingBox();
  expect(box?.width ?? 0).toBeGreaterThan(300);
  // The dialog fades in; `animations: 'disabled'` shows it as it ends up.
  await page.screenshot({ path: testInfo.outputPath('ticket.png'), animations: 'disabled' });
  await expectCleanLayout(page, testInfo, { root: 'app-ticket-sheet' });
});

// Back on the phone closes the ticket and stays on the trips screen.
test('trips — back closes the ticket, not the screen', async ({ page }) => {
  await mockApi(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Show ticket' }).waitFor();
  await expectBackClosesOverlay(page, async () => {
    await page.getByRole('button', { name: 'Show ticket' }).click();
    await page.locator('app-ticket-sheet img.code').first().waitFor();
  });
});

// A train running late is past by its timetable while you are still on it:
// its day stays on the list whole, not filed under past trips.
// A leg that is over stays with its day, folded to one line; tapped, it is
// whole again (its tickets with it), and it folds back.
test('trips — a leg whose arrival time has gone stays with its day, in one line', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-07T14:20:00Z') });
  await mockApi(page);
  await page.goto('/');
  await page.getByText('today ·').waitFor();
  const done = page.locator('button.done', { hasText: 'Eurostar' });
  await expect(done).toContainText('Eurostar · arrived 14:51 · London St Pancras Int’l → Paris Gare du Nord');
  await expect(page.locator('.leg .name', { hasText: 'Eurostar' })).toHaveCount(0);
  await expect(page.locator('app-next-up')).toContainText('TGV INOUI 9999');
  await page.screenshot({ path: testInfo.outputPath('folded.png') });
  await expectCleanLayout(page, testInfo);

  // The arrow that opens it and the one that folds it sit in one place, so
  // a second tap undoes the first.
  const openArrow = await done.locator('mat-icon', { hasText: 'expand_more' }).boundingBox();
  await done.click();
  await expect(page.locator('.leg .name', { hasText: 'Eurostar' })).toBeVisible();
  const foldArrow = await done.locator('mat-icon', { hasText: 'expand_less' }).boundingBox();
  await page.screenshot({ path: testInfo.outputPath('opened.png') });
  expect(Math.abs(foldArrow!.x - openArrow!.x)).toBeLessThanOrEqual(2);
  expect(Math.abs(foldArrow!.y - openArrow!.y)).toBeLessThanOrEqual(2);
  await done.click();
  await expect(page.locator('.leg .name', { hasText: 'Eurostar' })).toHaveCount(0);
});

// A late train says how late, at both ends, and where the platform moved to.
test('trips — a late train shows its expected times and platform @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/');
  const card = page.locator('.leg', { hasText: 'TGV INOUI 9999' });
  await expect(card).toContainText('45 min late');
  await expect(card).toContainText('60 min late');
  await expect(card).toContainText('platform 10');
  await expect(card).toContainText('Live · Transitous');
  await card.screenshot({ path: testInfo.outputPath('late.png') });
  await page.locator('app-day-strip').first().screenshot({ path: testInfo.outputPath('strip.png') });
  await expectCleanLayout(page, testInfo);
});

// On a train, the card is about that ride, not the next one.
test('trips — on board, the card says where and when the train arrives', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-07T16:30:00Z') });
  await mockApi(page);
  await page.goto('/');
  const card = page.locator('app-next-up');
  await expect(card).toContainText('On board');
  await expect(card).toContainText('TGV INOUI 9999 arrives at');
  await expect(card).toContainText('platform 10');
  await expect(card).not.toContainText('Next');
  await card.screenshot({ path: testInfo.outputPath('onboard.png') });
  await expectCleanLayout(page, testInfo);
});

// The commute, to work in the morning: when to leave for which train, the
// others after it, a line in trouble, and whose walk times it.
test('trips — the morning commute says when to leave for which train @ phone width', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-09T08:00:00Z') });
  await mockApi(page);
  const morning: Commute = {
    bound: 'work',
    phase: 'start',
    station: 'Example Park',
    walk: { median_min: 12, p80_min: 14, n: 59, source: 'health' },
    catches: [
      {
        line: 'Metropolitan',
        towards: 'Aldgate',
        leave_by: '2099-03-09T08:10:00Z',
        departs: '2099-03-09T08:24:00Z',
        arrives: '2099-03-09T09:05:00Z',
        changes: 0,
        live: true,
      },
      {
        line: 'Jubilee',
        towards: 'Stratford',
        leave_by: '2099-03-09T08:13:00Z',
        departs: '2099-03-09T08:27:00Z',
        arrives: '2099-03-09T09:12:00Z',
        changes: 1,
        live: true,
      },
    ],
    troubles: [{ line: 'Jubilee', status: 'Minor Delays', reason: null }],
    planned_at: '2099-03-09T07:59:00Z',
  };
  await page.route('**/api/commute', (r) => r.fulfill({ json: morning }));
  await page.goto('/');
  const card = page.locator('app-commute-card');
  await expect(card.locator('.kicker')).toHaveText('This morning');
  await expect(card.locator('.headline')).toContainText('Leave by');
  await expect(card.locator('.headline')).toContainText('for the Metropolitan at');
  await expect(card.locator('.sub')).toContainText('towards Aldgate · at work');
  await expect(card.locator('.other')).toContainText('or the Jubilee at');
  await expect(card.locator('.trouble')).toHaveText('Jubilee: Minor Delays');
  await expect(card.locator('.why')).toHaveText(
    'Walk to Example Park: 12–14 min',
  );
  await page.screenshot({ path: testInfo.outputPath('morning.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
});

// The way home in the evening: the same card, said from work.
test('trips — the evening commute says when to leave work and when you are home @ phone width', async ({
  page,
}, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-09T19:00:00Z') });
  await mockApi(page);
  const evening: Commute = {
    bound: 'home',
    phase: 'start',
    station: 'Example Cross',
    // Before health has measured the walk: TfL's, and the card says so.
    walk: { median_min: 9, p80_min: 11, n: 0, source: 'planner' },
    catches: [
      {
        line: 'Metropolitan',
        towards: 'Uxbridge',
        leave_by: '2099-03-09T19:12:00Z',
        departs: '2099-03-09T19:23:00Z',
        arrives: '2099-03-09T20:05:00Z',
        changes: 0,
        live: true,
      },
    ],
    troubles: [],
    planned_at: '2099-03-09T18:59:00Z',
  };
  await page.route('**/api/commute', (r) => r.fulfill({ json: evening }));
  await page.goto('/');
  const card = page.locator('app-commute-card');
  await expect(card.locator('.kicker')).toHaveText('Going home');
  await expect(card.locator('.sub')).toContainText('towards Uxbridge · home at');
  await expect(card.locator('.why')).toHaveText(
    'Walk to Example Cross: 9–11 min · TfL’s estimate',
  );
  await page.screenshot({ path: testInfo.outputPath('evening.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
});

// Under way: at the station the card names the next train; once the train
// has gone with the owner, it says when they will be home.
test('trips — the commute follows you to the station and onto the train @ phone width', async ({
  page,
}, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-09T19:20:00Z') });
  await mockApi(page);
  const train = {
    line: 'Metropolitan',
    towards: 'Uxbridge',
    leave_by: '2099-03-09T19:12:00Z',
    departs: '2099-03-09T19:23:00Z',
    arrives: '2099-03-09T20:05:00Z',
    changes: 0,
    live: true,
  };
  let now: Commute = {
    bound: 'home',
    phase: 'station',
    station: 'Example Cross',
    walk: { median_min: 9, p80_min: 11, n: 80, source: 'health' },
    catches: [train, { ...train, departs: '2099-03-09T19:27:00Z', arrives: '2099-03-09T20:09:00Z' }],
    troubles: [],
    planned_at: '2099-03-09T19:19:00Z',
  };
  await page.route('**/api/commute', (r) => r.fulfill({ json: now }));
  await page.goto('/');
  const card = page.locator('app-commute-card');
  await expect(card.locator('.kicker')).toHaveText('At Example Cross');
  await expect(card.locator('.headline')).toContainText('The Metropolitan at');
  await expect(card.locator('.sub')).toContainText('towards Uxbridge · home at');
  await expect(card.locator('.other')).toHaveCount(1);
  // The walk is behind them.
  await expect(card.locator('.why')).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('at-station.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);

  now = { ...now, phase: 'aboard', catches: [train] };
  await page.reload();
  await expect(card.locator('.kicker')).toHaveText('On the Metropolitan');
  await expect(card.locator('.headline')).toContainText('Home at');
  await expect(card.locator('.sub')).toHaveText('towards Uxbridge');
  await page.screenshot({ path: testInfo.outputPath('aboard.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
});

// A line in trouble somewhere else: the card says where, in TfL's words.
test('trips — the commute card says where a line is in trouble', async ({ page }, testInfo) => {
  await page.clock.install({ time: new Date('2099-03-09T09:00:00Z') });
  await mockApi(page);
  const commute: Commute = {
    bound: 'work',
    phase: 'start',
    station: 'Somewhere Park',
    walk: { median_min: 12, p80_min: 13, n: 40, source: 'health' },
    catches: [
      {
        line: 'Metropolitan',
        towards: 'Aldgate',
        leave_by: '2099-03-09T09:20:00Z',
        departs: '2099-03-09T09:34:00Z',
        arrives: '2099-03-09T10:02:00Z',
        changes: 0,
        live: true,
      },
    ],
    troubles: [
      {
        line: 'Metropolitan',
        status: 'Severe Delays',
        reason:
          'Metropolitan Line: Severe delays between Far Hill and Farther Junction due to train cancellations. GOOD SERVICE on the rest of the line.',
      },
      { line: 'Jubilee', status: 'Minor Delays', reason: null },
    ],
    planned_at: '2099-03-09T08:59:00Z',
  };
  await page.route('**/api/commute', (r) => r.fulfill({ json: commute }));
  await page.goto('/');
  const card = page.locator('app-commute-card');
  await expect(card.locator('.trouble').first()).toContainText('GOOD SERVICE on the rest of the line');
  await expect(card.locator('.trouble').nth(1)).toHaveText('Jubilee: Minor Delays');
  await card.screenshot({ path: testInfo.outputPath('commute-trouble.png') });
  await expectCleanLayout(page, testInfo);

  // TfL not saying is not the same as no trouble.
  await page.route('**/api/commute', (r) => r.fulfill({ json: { ...commute, troubles: null } satisfies Commute }));
  await page.reload();
  await expect(card).toContainText('line status is not available');
  await expect(card.locator('.trouble')).toHaveCount(0);
  await card.screenshot({ path: testInfo.outputPath('commute-status-unknown.png') });

  // Nothing runs: said, with no train made up.
  await page.route('**/api/commute', (r) =>
    r.fulfill({ json: { ...commute, catches: [], troubles: [] } satisfies Commute }),
  );
  await page.reload();
  await expect(card).toContainText('No train to catch from Somewhere Park just now');
  await card.screenshot({ path: testInfo.outputPath('commute-no-train.png') });
  await expectCleanLayout(page, testInfo);
});
