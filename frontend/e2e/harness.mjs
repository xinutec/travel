// The app-specific half of the shared phone-width harness (@xinutec/ui-harness).
// Read by BOTH playwright.config.ts and the harness's static server, so there is
// one place to say what this app is and no port to keep in step — the port is
// allocated from `app`.
//
// The layout specs `page.route` everything. The offline spec cannot (a service
// worker answers before a route would), so the server answers the read API
// itself: one booked train with a ticket, far ahead, invented.

const when = (local, zone, utc) => ({ local, zone, utc });

/** @type {import('@xinutec/ui-harness/config').HarnessSpec} */
export default {
  app: 'travel',
  dist: 'dist/travel-web/browser',
  api: {
    '/api/gmail': { linked: true, last_sync_at: null, last_error: null, messages: 1, syncing: null },
    '/api/alerts': { sends: false, subscribe: null },
    '/api/saved/home': null,
    '/api/saved/work': null,
    '/api/commute': null,
    '/api/unread': [],
    '/api/itinerary': [
      {
        kind: 'train',
        reference: 'TESTOF',
        provider: 'Eurostar',
        name: 'Eurostar 9999',
        from: { name: 'Paris Gare du Nord', town: 'Paris', country: 'FR', geo: null },
        to: { name: 'London St Pancras Int’l', town: 'London', country: 'GB', geo: null },
        starts: when('2099-03-07T17:06', 'Europe/Paris', '2099-03-07T16:06:00Z'),
        ends: when('2099-03-07T18:39', 'Europe/London', '2099-03-07T18:39:00Z'),
        seat: 'Coach 14, seat 65',
        ticket: null,
        tickets: [{ format: 'aztec', payload: 'TESTOFFLINETICKET0001', binary: false }],
        cancelled: false,
        arrive_by: when(null, null, null),
        be_there: null,
        leave: null,
        here_until: null,
        walk: null,
        home_way: null,
        messages: [1],
        status: null,
        trip: { id: '2099-03-07', title: 'London' },
      },
    ],
  },
};
