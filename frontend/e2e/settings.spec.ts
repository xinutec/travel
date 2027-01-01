import { devices, expect, test, type Page } from '@playwright/test';
import { expectCleanLayout } from '@xinutec/ui-harness';

import type { SavedPlace, Unread } from '../src/app/models';
import { GMAIL, mock } from './api';
import { expectReadable } from './contrast';

test.use({ timezoneId: 'Europe/London', locale: 'en-GB' });

test('settings — a read in progress lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mock(page, { gmail: { ...GMAIL, syncing: { done: 123, total: 618 } } });
  await page.goto('/settings');
  await page.getByText('123 of 618').waitFor();
  await expectCleanLayout(page, testInfo);
});

test('settings — not linked says so @ phone width', async ({ page }, testInfo) => {
  await mock(page, { gmail: { ...GMAIL, linked: false, last_sync_at: null, messages: 0 } });
  await page.goto('/settings');
  await page.getByText('reads no Gmail for you').waitFor();
  await expectCleanLayout(page, testInfo);
  await page.goto('/');
  await expect(page.getByText('This server reads no Gmail for you')).toBeVisible();
});

test('settings — messages on a phone are in the ntfy app @ phone width', async ({ page }, testInfo) => {
  await mock(page, {});
  await page.goto('/settings');
  // An https link there opens the browser, and its copy doubles each message.
  const open = page.getByRole('link', { name: 'Open in ntfy' });
  await expect(open).toHaveAttribute('href', 'ntfy://alerts.example/travel');
  await expect(page.getByText('through the ntfy app')).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath('settings.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
  await expectReadable(page);
});

test.describe('on a computer', () => {
  test.use({ userAgent: devices['Desktop Chrome'].userAgent });

  test('settings — messages are on the page of the topic', async ({ page }) => {
    await mock(page, {});
    await page.goto('/settings');
    const open = page.getByRole('link', { name: 'Open in ntfy' });
    await expect(open).toHaveAttribute('href', 'https://alerts.example/travel');
    await expect(open).toHaveAttribute('target', '_blank');
  });
});

test('settings — no messages says so @ phone width', async ({ page }, testInfo) => {
  await mock(page, { alerts: { sends: false, subscribe: null } });
  await page.goto('/settings');
  await page.getByText('sends you no messages').waitFor();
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
  await mock(page, {});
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
  await mock(page, {});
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
  await mock(page, {});
  await mockSaved(page, 'home', { label: 'Example Road, Brent', lat: 51.55, lon: -0.29 });
  await mockSaved(page, 'work', { label: '2 Example Square, Camden', lat: 51.54, lon: -0.14 });
  await page.goto('/settings');
  await expect(card(page, 'work').getByText('On working days the way there and back is planned.')).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath('home-and-work.png'), fullPage: true });
  await expectCleanLayout(page, testInfo);
});

test('settings — a place can be renamed, its position kept', async ({ page }) => {
  await mock(page, {});
  const home = await mockSaved(page, 'home', { label: 'Example Road, Brent', lat: 51.55, lon: -0.29 });
  await page.goto('/settings');
  const h = card(page, 'home');
  await h.getByRole('button', { name: 'Rename' }).click();
  await h.getByLabel('Name').fill('59 Example Road');
  await h.getByRole('button', { name: 'Save' }).click();
  await expect(h.getByText('59 Example Road')).toBeVisible();
  expect(home.place).toEqual({ label: '59 Example Road', lat: 51.55, lon: -0.29 });
});

const UNBROKEN = 'ICExxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx';
const UNREAD: Unread[] = [
  {
    id: 1,
    gmail_id: '18c0ffee',
    received_at: '2029-11-26T14:00:00Z',
    sender: 'Example Rail <no-reply-very-long-address-for-testing@notifications.rail.example>',
    subject: 'Your journey ' + UNBROKEN + ' has a new platform and a reminder to bring your ID',
    error: null,
  },
  {
    id: 2,
    gmail_id: '18c0ffef',
    received_at: '2029-11-25T09:00:00Z',
    sender: 'Example Air <a@air.example>',
    subject: 'Boarding pass',
    error: 'the extractor exited exit status: 1: ' + UNBROKEN,
  },
];

test('not understood — long subjects and a failed read fit @ phone width', async ({ page }, testInfo) => {
  await mock(page, { unread: UNREAD });
  await page.goto('/settings');
  await page.getByRole('link', { name: 'Not understood' }).click();
  // Grouped by sender and collapsed: open both, so the long lines are measured.
  await page.getByText('rail.example', { exact: true }).click();
  await page.getByText('air.example', { exact: true }).click();
  await page.getByText('Boarding pass').waitFor();
  await expectCleanLayout(page, testInfo);
  await expectReadable(page);
});
