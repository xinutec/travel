import type { Page } from '@playwright/test';

import type { AlertsStatus, Commute, GmailStatus, Leg, SavedPlace, Unread } from '../src/app/models';

/** What the backend answers, typed as it does. */
export interface Answers {
  itinerary: Leg[];
  commute: Commute | null;
  gmail: GmailStatus;
  alerts: AlertsStatus;
  unread: Unread[];
}

export const GMAIL: GmailStatus = {
  linked: true,
  last_sync_at: '2030-03-06T08:00:00Z',
  last_error: null,
  messages: 12_345,
  syncing: null,
};

const NOTHING: Answers = {
  itinerary: [],
  commute: null,
  gmail: GMAIL,
  alerts: { sends: true, subscribe: 'https://alerts.example/travel' },
  unread: [],
};

/** The backend, mocked, and the clock the page reads, stopped at `time`. */
export async function mock(page: Page, answers: Partial<Answers>, time?: string): Promise<void> {
  if (time) await page.clock.install({ time: new Date(time) });
  const { itinerary, commute, gmail, alerts, unread } = { ...NOTHING, ...answers };
  await page.route('**/api/itinerary', (r) => r.fulfill({ json: itinerary satisfies Leg[] }));
  await page.route('**/api/commute', (r) => r.fulfill({ json: commute satisfies Commute | null }));
  await page.route('**/api/gmail', (r) => r.fulfill({ json: gmail satisfies GmailStatus }));
  await page.route('**/api/alerts', (r) => r.fulfill({ json: alerts satisfies AlertsStatus }));
  await page.route('**/api/unread', (r) => r.fulfill({ json: unread satisfies Unread[] }));
  await page.route('**/api/saved/*', (r) => r.fulfill({ json: null satisfies SavedPlace | null }));
}
