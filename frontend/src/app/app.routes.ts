import { Routes } from '@angular/router';

import { Home } from './features/home/home';
import { Settings } from './features/settings/settings';
import { TripPage } from './features/trip/trip-page';
import { Unread } from './features/unread/unread';
import { WalkPage } from './features/walk/walk-page';

// Eager components (the fleet forbids lazy loadComponent): a few small views,
// nothing to code-split.
export const routes: Routes = [
  { path: '', component: Home, title: 'Travel' },
  { path: 'trip/:id', component: TripPage, title: 'Travel — trip', data: { up: '/' } },
  { path: 'trip/:id/walk', component: WalkPage, title: 'Travel — moment by moment', data: { up: '/trip/:id' } },
  { path: 'settings', component: Settings, title: 'Travel — settings', data: { up: '/' } },
  { path: 'unread', component: Unread, title: 'Travel — not understood', data: { up: '/settings' } },
  { path: '**', redirectTo: '' },
];
