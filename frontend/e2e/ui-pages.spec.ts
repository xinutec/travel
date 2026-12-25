import { expect, test } from '@playwright/test';
import {
  expectBackGoesUp,
  expectCleanLayout,
  expectRecoversFromMissingBundle,
  expectUpInTheBar,
  expectViewportIsPhone,
} from '@xinutec/ui-harness';
import { routesFrom, screens } from '@xinutec/ui-harness/routes';

import { mock } from './api';
import { LONG } from './moments';

/**
 * Phone-width layout checks for travel (412px). Every screen in the route table
 * (`routes.json`), not only those another spec opens: no text collisions,
 * nothing spilling past the viewport, and a way up. What each screen says is in
 * the specs beside this one. Everything they show is invented.
 */
test.use({ timezoneId: 'Europe/London', locale: 'en-GB' });

const NOW = '2030-03-06T08:15:00Z';

for (const { route, url } of screens(routesFrom('e2e/routes.json'), { id: '2030-03-08' })) {
  test(`${route} lays out cleanly @ phone width`, async ({ page }, testInfo) => {
    await mock(page, { itinerary: LONG }, NOW);
    await page.goto(url);
    await page.waitForLoadState('networkidle');
    await expectCleanLayout(page, testInfo);
    if (url === '/') return;
    await expectUpInTheBar(page);
    await expect(page.getByRole('heading', { level: 1 })).not.toBeEmpty();
  });

  test(`${route} opened first goes up on back`, async ({ page }) => {
    await mock(page, { itinerary: LONG }, NOW);
    await expectBackGoesUp(page, url);
  });
}

test('the suite really runs at phone geometry', async ({ page }) => {
  await mock(page, {});
  await page.goto('/');
  await expectViewportIsPhone(page);
});

// A service worker can serve an index naming a bundle a later deploy removed, and
// the app's own update handling is inside that bundle. The recovery is inline in
// `src/index.html`; this is the check that it is there and works.
test('a bundle a deploy removed reloads into the app, not a blank screen', async ({ page }) => {
  await mock(page, {});
  await expectRecoversFromMissingBundle(page, '/', 'text=Nothing booked');
});
