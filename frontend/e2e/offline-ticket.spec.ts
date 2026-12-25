import { expect, test, type Page } from '@playwright/test';

import { waitForCachedShell } from './sw-ready';

// At the gate with no signal: the app, opened cold with no network, still has
// the trip and opens its ticket, drawn on the phone. Two copies make that
// certain, and each is tested with the other taken away: the service worker's
// cache of the itinerary, and the app's own kept copy (kept.ts).

/** The worker's cache of API answers, by its exact name (`:data:api:cache`). */
async function workerHasItinerary(page: Page): Promise<boolean> {
  return page.evaluate(async () => {
    for (const k of await caches.keys()) {
      if (k.endsWith(':data:api:cache') && (await (await caches.open(k)).match('/api/itinerary'))) return true;
    }
    return false;
  });
}

/** The trip, among what is booked, and the ticket on its page. */
const trip = (page: Page) => page.getByRole('link', { name: /London/ });

async function opensTheTicketOffline(page: Page): Promise<void> {
  await trip(page).click();
  await page.getByRole('button', { name: 'Ticket for Eurostar 9999' }).click();
  const code = page.locator('app-ticket-sheet img.code');
  await expect(code).toBeVisible();
  // Drawn, not a broken image.
  expect(await code.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  await expect(page.locator('app-ticket-sheet')).toContainText('Coach 14, seat 65');
}

test('a ticket opens offline from a cold start, from the worker’s cache', async ({ page, context }) => {
  await page.goto('/');
  await waitForCachedShell(page);
  // The first visit was not yet the worker's: load once more through it.
  await page.reload();
  await expect(trip(page)).toBeVisible();
  await expect.poll(() => workerHasItinerary(page), { timeout: 20_000 }).toBe(true);
  // Only the worker's copy.
  await page.evaluate(() => localStorage.clear());

  await context.setOffline(true);
  await page.goto('/');
  await opensTheTicketOffline(page);
});

test('a ticket opens offline from a cold start, from the app’s own copy', async ({ page, context }) => {
  await page.goto('/');
  await expect(trip(page)).toBeVisible();
  await waitForCachedShell(page);
  // Only the app's copy: the worker keeps the shell, not the itinerary.
  await page.evaluate(async () => {
    for (const k of await caches.keys()) if (k.includes(':data:')) await caches.delete(k);
  });
  expect(await workerHasItinerary(page)).toBe(false);

  await context.setOffline(true);
  await page.goto('/');
  await expect(page.getByText('No signal. As of')).toBeVisible();
  await opensTheTicketOffline(page);
});
