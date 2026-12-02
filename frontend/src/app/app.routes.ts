import { Routes } from '@angular/router';

import { Settings } from './features/settings/settings';
import { Trips } from './features/trips/trips';
import { Unread } from './features/unread/unread';

// Eager components (the fleet forbids lazy loadComponent): three small views,
// nothing to code-split. Each is a tab of its own, so none has an up.
export const routes: Routes = [
  { path: '', component: Trips, title: 'Travel' },
  { path: 'unread', component: Unread, title: 'Travel — not understood', data: { top: true } },
  { path: 'settings', component: Settings, title: 'Travel — settings', data: { top: true } },
  { path: '**', redirectTo: '' },
];
