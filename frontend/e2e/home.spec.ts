import { expect, test } from '@playwright/test';
import { expectCleanLayout } from '@xinutec/ui-harness';

import type { Commute, Leg, Unread } from '../src/app/models';
import { TRIP, commute, eurostar } from '../src/app/testing/bookings';
import { mock } from './api';
import { expectReadable } from './contrast';
import { LONG, MOMENTS, TICKETED } from './moments';

// The one screen, in every moment it has, at phone width: what it says, that it
// fits, and that it can be read.
test.use({ timezoneId: 'Europe/London', locale: 'en-GB' });

for (const [name, { time, legs, commute: c, says }] of Object.entries(MOMENTS)) {
  test(`home — ${name}`, async ({ page }, testInfo) => {
    await mock(page, { itinerary: legs, commute: c ?? null }, time);
    await page.goto('/');
    for (const text of says) await expect(page.locator('app-root')).toContainText(text);
    await page.screenshot({ path: testInfo.outputPath(`${name}.png`), fullPage: true });
    await expectCleanLayout(page, testInfo);
    await expectReadable(page);
    // A reader with large text has the same screen, only longer.
    await page.addStyleTag({ content: 'html { font-size: 137% }' });
    await expectCleanLayout(page, testInfo);
  });
}

// A failed load is an error with a way back, never "nothing booked": the two
// look alike to a reader, and only one of them is true.
test('home — a failed load says so, not "nothing booked", and Retry recovers', async ({ page }) => {
  await mock(page, {}, MOMENTS['a trip ahead'].time);
  let fail = true;
  await page.route('**/api/itinerary', (r) =>
    fail ? r.fulfill({ status: 500, body: 'internal error' }) : r.fulfill({ json: TRIP satisfies Leg[] }),
  );
  await page.goto('/');
  await page.getByText('Could not load your trips.').waitFor();
  await expect(page.getByText('Nothing booked')).toHaveCount(0);
  fail = false;
  await page.getByRole('button', { name: 'Retry' }).click();
  await expect(page.locator('app-trip-card')).toContainText('Strasbourg');
  await expect(page.getByText('Could not load your trips.')).toHaveCount(0);
});

// The server re-checks trains every two minutes near the time; a page left
// open must not keep showing the morning's status.
test('home — an open page asks again every two minutes', async ({ page }) => {
  await mock(page, {}, MOMENTS['setting off'].time);
  let asked = 0;
  await page.route('**/api/itinerary', (r) => {
    asked += 1;
    return r.fulfill({ json: TRIP satisfies Leg[] });
  });
  await page.goto('/');
  await page.getByText('Be at London St Pancras by').waitFor();
  expect(asked).toBe(1);
  await page.clock.runFor(61_000);
  await expect(page.locator('app-big-answer')).toContainText('in 1 h 16');
  expect(asked).toBe(1);
  await page.clock.runFor(60_000);
  await expect.poll(() => asked).toBe(2);
});

const AT_ST_PANCRAS = { latitude: 51.5312, longitude: -0.1262, accuracy: 20 };

// Online the server decides where the owner is (OwnTracks): a computer at home
// is not where they are. Offline, the device in the hand stands in.
test('home — the device’s own location counts only offline', async ({ page }) => {
  await page.context().grantPermissions(['geolocation']);
  await page.context().setGeolocation(AT_ST_PANCRAS);
  await mock(page, { itinerary: TICKETED }, '2030-03-08T08:30:00Z');
  await page.goto('/');
  await page.getByText('Be at London St Pancras by').waitFor();
  await page.route('**/api/itinerary', (r) => r.abort());
  await page.reload();
  await page.getByText('Gates close').waitFor();
  await expect(page.getByText('No signal. As of 08:30.')).toBeVisible();
  await expect(page.locator('app-ticket-card img.code')).toBeVisible();
});

// Under ground is where the commute is looked at: the last plan stands, dated,
// also in an app opened there, until its train is in.
test('home — with no signal the commute stands until its train is in', async ({ page }) => {
  await mock(page, { commute: { ...commute, phase: 'aboard' } }, '2030-03-06T08:45:00Z');
  await page.goto('/');
  await page.getByText('At work at').waitFor();
  await page.route('**/api/*', (r) => r.abort());
  await page.clock.runFor(10 * 60_000);
  await expect(page.locator('app-big-answer')).toContainText('in 14 min');
  await expect(page.getByText('No signal. As of 08:45.')).toBeVisible();
  await page.reload();
  await expect(page.locator('app-big-answer')).toContainText('At work at09:09');
  await page.clock.runFor(15 * 60_000);
  await expect(page.getByText('Nothing booked')).toBeVisible();
});

// The copy an older app kept, its bookings without their trips: drawn, all of
// them would be without a date.
test('home — a copy an older app kept is not drawn', async ({ page }) => {
  await mock(page, {}, MOMENTS['the commute'].time);
  await page.addInitScript(
    (value) => localStorage.setItem('travel:kept:itinerary', JSON.stringify({ at: '2030-03-05T09:00:00Z', value })),
    TICKETED.map((l) => ({ ...l, trip: undefined })),
  );
  await page.route('**/api/itinerary', () => undefined);
  await page.goto('/');
  await page.locator('mat-progress-bar').waitFor();
  await page.clock.runFor(2_000);
  await expect(page.getByText('Without a date')).toHaveCount(0);
});

// The commute may be what the first screen is about: it waits for it, a moment.
test('home — a slow commute changes no screen under the reader, nor holds one up', async ({ page }) => {
  await mock(page, { itinerary: TICKETED }, MOMENTS['the commute'].time);
  let answer = (): void => undefined;
  const slow = new Promise<void>((done) => (answer = done));
  await page.route('**/api/commute', async (r) => {
    await slow;
    await r.fulfill({ json: commute satisfies Commute });
  });
  await page.goto('/');
  await page.locator('mat-progress-bar').waitFor();
  await expect(page.getByText('Next trip in')).toHaveCount(0);
  await page.clock.runFor(1_500);
  await expect(page.getByText('Next trip in')).toBeVisible();
  answer();
  await expect(page.getByText('Leave by')).toBeVisible();
});

// With no signal the service worker answers from its cache: an answer like any
// other but for the date it was given.
test('home — an old answer says how old it is', async ({ page }) => {
  await mock(page, {}, '2030-03-08T08:30:00Z');
  const date = new Date('2030-03-07T21:05:00Z').toUTCString();
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: TRIP satisfies Leg[], headers: { date } }));
  await page.goto('/');
  await expect(page.getByText('No signal. As of 21:05 on 7 March.')).toBeVisible();
});

// Trains no longer looked up: their times may have moved unseen.
test('home — train times the server stopped checking say so', async ({ page }) => {
  const checked: Leg = {
    ...eurostar,
    status: { source: 'Transitous', checked_at: '2030-03-08T07:20:00Z', departure: null, arrival: null, cancelled: false, real_time: true },
  };
  await mock(page, { itinerary: [checked] }, '2030-03-08T07:44:00Z');
  await page.goto('/');
  await expect(page.getByText('Train times as of 07:20')).toBeVisible();
});

test('home — TfL’s own words on a line are one tap away', async ({ page }) => {
  const { time, legs, commute: c } = MOMENTS['the commute in trouble'];
  await mock(page, { itinerary: legs, commute: c }, time);
  await page.goto('/');
  const line = page.getByRole('button', { name: 'Metropolitan: part suspended' });
  await expect(page.getByText('due to a faulty train')).toHaveCount(0);
  await line.click();
  await expect(line).toContainText('due to a faulty train. GOOD SERVICE on the rest of the line.');
  await line.click();
  await expect(page.getByText('due to a faulty train')).toHaveCount(0);
});

test('home — a booking email that could not be read is worth a word for two weeks', async ({ page }) => {
  const mail = { id: 1, gmail_id: 'a', received_at: '2030-02-25T14:00:00Z', sender: 'a@air.example', subject: 'Boarding pass' };
  await mock(page, { unread: [{ ...mail, error: 'exit status: 1' }] }, '2030-03-06T08:15:00Z');
  await page.goto('/');
  await page.getByRole('link', { name: 'A booking email could not be read' }).click();
  await expect(page).toHaveURL(/\/unread$/);
  await expect(page.getByRole('heading', { name: 'Not understood' })).toBeVisible();

  // One that was read and held nothing, or an old one: not here.
  for (const m of [{ ...mail, error: null }, { ...mail, received_at: '2030-02-01T14:00:00Z', error: 'exit status: 1' }]) {
    await page.route('**/api/unread', (r) => r.fulfill({ json: [m] satisfies Unread[] }));
    await page.goto('/');
    await page.getByText('Nothing booked').waitFor();
    await expect(page.getByText('could not be read')).toHaveCount(0);
  }
});

// Material's ripple and Angular's router both listen on the card.
test('home — a trip opens to all its days, and back', async ({ page }, testInfo) => {
  await mock(page, { itinerary: TICKETED, commute }, MOMENTS['the commute'].time);
  await page.goto('/');
  await page.getByRole('link', { name: /Strasbourg/ }).click();
  await expect(page.getByRole('heading', { name: 'Friday 8 March' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Sunday 10 March' })).toBeVisible();
  await expectCleanLayout(page, testInfo);
  await page.goBack();
  await expect(page.getByText('Leave by')).toBeVisible();
});

test('home — a ticket with no date is still at hand', async ({ page }) => {
  await mock(page, { itinerary: LONG }, MOMENTS['nothing booked'].time);
  await page.goto('/');
  await page.getByRole('button', { name: /^Ticket for City Single Ticket/ }).click();
  await expect(page.locator('app-ticket-sheet img.code')).toBeVisible();
});
