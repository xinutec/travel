import { expect, test } from '@playwright/test';
import { expectBackClosesOverlay, expectCleanLayout } from '@xinutec/ui-harness';

import type { Pdf } from '../src/app/models';
import { eurostar, lateBy, tgv } from '../src/app/testing/bookings';
import { mock } from './api';
import { expectReadable } from './contrast';
import { LONG, TICKETED } from './moments';

test.use({ timezoneId: 'Europe/London', locale: 'en-GB' });

const TRIP_PAGE = '/trip/2030-03-08';
const BEFORE = '2030-03-06T08:15:00Z';

test('trip — a booking opens to its details, and folds back where it was', async ({ page }, testInfo) => {
  await mock(page, { itinerary: [{ ...lateBy(12), ticket: 'Plus' }, tgv] }, BEFORE);
  await page.goto(TRIP_PAGE);
  const row = page.getByRole('button', { name: /^Eurostar 9014/ });
  await expect(row).toHaveAttribute('aria-expanded', 'false');
  const shut = await row.locator('mat-icon').boundingBox();
  await row.click();
  const details = page.locator('.opened').first();
  await expect(details).toContainText('BookingTESTES');
  await expect(details).toContainText('Booked for10:31, in at 13:49');
  await expect(details).toContainText('Be thereby 09:01: as Eurostar asked');
  await expect(details).toContainText('Timeslive, from Transitous at 10:20');
  await expectCleanLayout(page, testInfo);
  // One tap undoes the other: the arrow has not moved.
  const open = await row.locator('mat-icon').boundingBox();
  expect(Math.abs(open!.x - shut!.x) + Math.abs(open!.y - shut!.y)).toBeLessThanOrEqual(2);
  await row.click();
  await expect(page.locator('.opened')).toHaveCount(0);
});

test('trip — the walk between two stations opens to its way', async ({ page }) => {
  const line: [number, number][] = [
    [48.8809, 2.3553],
    [48.878, 2.357],
    [48.8768, 2.3591],
  ];
  await mock(page, { itinerary: [eurostar, { ...tgv, walk: { ...tgv.walk!, line } }] }, BEFORE);
  await page.goto(TRIP_PAGE);
  await page.getByRole('button', { name: /^Paris Gare du Nord/ }).click();
  await expect(page.locator('app-walk-sketch')).toContainText('11 min on foot from Paris Gare du Nord, 780 m by Rue d’Alsace, with stairs');
  await expect(page.locator('app-walk-sketch polyline')).toHaveCount(1);
});

test('trip — names as long as they come fit, open too', async ({ page }, testInfo) => {
  await mock(page, { itinerary: LONG }, BEFORE);
  await page.goto(TRIP_PAGE);
  await expect(page.getByText('cancelled')).toBeVisible();
  await expect(page.getByText('platform 10, not 9')).toBeVisible();
  await expect(page.getByText('ComodRivadavia time')).toBeVisible();
  for (const row of await page.locator('button.what').all()) await row.click();
  await page.screenshot({ path: testInfo.outputPath('long.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
  await expectReadable(page);
});

test('trip — one no longer booked says so', async ({ page }) => {
  await mock(page, {}, BEFORE);
  await page.goto('/trip/2030-01-01');
  await expect(page.getByText('This trip is no longer booked.')).toBeVisible();
});

// How the trip will go, or went: each screen the home screen has for it, in
// order, at a time while it lasts.
test('trip — walked through, moment by moment', async ({ page }, testInfo) => {
  await mock(page, { itinerary: TICKETED }, BEFORE);
  await page.goto(TRIP_PAGE);
  await page.getByRole('button', { name: 'Walk through it, moment by moment' }).click();
  const answer = page.locator('app-big-answer');
  const later = page.getByRole('button', { name: 'The moment after' });
  await expect(answer).toContainText('Tomorrow, be at London St Pancras by');
  await expect(page.getByRole('button', { name: 'The moment before' })).toBeDisabled();
  const at = page.locator('footer small');
  const steps = Number((await at.innerText()).split(' of ')[1]);
  const says: string[] = [];
  for (let step = 2; step <= steps; step++) {
    await later.click();
    await expect(at).toHaveText(`${step} of ${steps}`);
    says.push(await answer.locator('.say').innerText());
    await expectCleanLayout(page, testInfo);
  }
  await expect(later).toBeDisabled();
  expect(says).toEqual(expect.arrayContaining(['Gates close', 'In Paris at', 'In Strasbourg until']));
  expect(says.at(-1)).toBe('In London at');
  await page.keyboard.press('ArrowLeft');
  await expect(at).toHaveText(`${steps - 1} of ${steps}`);
  await page.getByRole('button', { name: 'back' }).click();
  await expect(page.getByRole('heading', { name: 'Friday 8 March' })).toBeVisible();
});

// At the gate: the code drawn on the phone, the seat and the reference under
// it, a second ticket a swipe away, and the operator's own PDF.
test('ticket — opens full screen with its code', async ({ page }, testInfo) => {
  const two = [
    { format: 'aztec', payload: btoa('#UT01TEST'.padEnd(330, '\u00a7')), binary: true } as const,
    { format: 'pdf417', payload: 'TEST ' + '1234567890 '.repeat(15), binary: false } as const,
  ];
  await mock(page, { itinerary: [{ ...eurostar, tickets: two, messages: [1] }] }, BEFORE);
  // The booking email carries the whole trip's PDFs, each named by its booking.
  await page.route('**/api/messages/1/pdfs', (r) =>
    r.fulfill({
      json: [
        { index: 0, name: 'TESTTG_Paris_Ticket1.pdf', bytes: 1000 },
        { index: 1, name: 'TESTES_London_Ticket1.pdf', bytes: 1000 },
      ] satisfies Pdf[],
    }),
  );
  await page.goto(TRIP_PAGE);
  await page.getByRole('button', { name: 'Ticket for Eurostar 9014' }).click();
  const sheet = page.locator('app-ticket-sheet');
  await expect(sheet.getByRole('link', { name: 'Open the PDF' })).toHaveAttribute('href', '/api/messages/1/pdfs/1');
  // Measured once the dialog has finished fading in, not through it.
  await page.locator('.mat-mdc-dialog-container.mdc-dialog--open').waitFor();
  await expect(sheet.locator('img.code')).toHaveCount(2);
  await expect(sheet).toContainText('Coach 4, seat 32');
  await expect(sheet).toContainText('TESTES');
  await expect(sheet).toContainText('1 of 2');
  const box = await sheet.locator('img.code').first().boundingBox();
  expect(box?.width ?? 0).toBeGreaterThan(300);
  await page.screenshot({ path: testInfo.outputPath('ticket.png'), animations: 'disabled' });
  await expectCleanLayout(page, testInfo, { root: 'app-ticket-sheet' });
});

test('ticket — the one at the gate opens as large as the phone, and back closes it', async ({ page }) => {
  await mock(page, { itinerary: TICKETED }, '2030-03-08T09:12:00Z');
  await page.goto('/');
  await page.locator('app-ticket-card img.code').waitFor();
  await expectBackClosesOverlay(page, async () => {
    await page.getByRole('button', { name: 'Show the ticket full screen' }).click();
    await page.locator('app-ticket-sheet img.code').waitFor();
  });
});
