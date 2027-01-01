import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { DecimalPipe } from '@angular/common';
import { httpResource } from '@angular/common/http';
import { MatButtonModule } from '@angular/material/button';
import { MatCardModule } from '@angular/material/card';
import { MatProgressBarModule } from '@angular/material/progress-bar';
import { RouterLink } from '@angular/router';
import { scaffoldTitle } from '@xinutec/ui-scaffold';

import { BUILD_INFO } from '../../build-info';
import { LoadState } from '../../shared/load-state';
import { AlertsStatus, GmailStatus } from '../../models';
import { TravelApi } from '../../travel-api';
import { SavedPlaceCard } from './saved-place-card';
import { said } from './said';

/** How often the status is asked for while a read runs. */
const POLL_MS = 2000;

const STAMP = new Intl.DateTimeFormat('en-GB', {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
});

/** Android has ntfy's app, and only ntfy's own links open it. */
const NTFY_APP = navigator.userAgent.includes('Android');

/** The owner's places, where alerts go, and the Gmail link and its reading. */
@Component({
  selector: 'app-settings',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    DecimalPipe,
    RouterLink,
    MatButtonModule,
    MatCardModule,
    MatProgressBarModule,
    LoadState,
    SavedPlaceCard,
  ],
  templateUrl: './settings.html',
  styleUrl: './settings.scss',
})
export class Settings {
  private readonly api = inject(TravelApi);

  readonly build = BUILD_INFO;
  readonly status = httpResource<GmailStatus>(() => '/api/gmail');
  readonly alerts = httpResource<AlertsStatus>(() => '/api/alerts');
  readonly busy = signal(false);
  readonly problem = signal<string | null>(null);

  readonly inNtfyApp = NTFY_APP;
  /** Where the messages are: the app on a phone, as its page opened there
   *  offers to install itself beside the app, and then each comes twice. */
  readonly ntfy = computed(() => {
    const page = this.alerts.hasValue() ? this.alerts.value().subscribe : null;
    return page && NTFY_APP ? page.replace(/^https:/, 'ntfy:') : page;
  });

  readonly syncing = computed(() => (this.status.hasValue() ? this.status.value().syncing : null));
  readonly percent = computed(() => {
    const s = this.syncing();
    return s && s.total > 0 ? (s.done / s.total) * 100 : null;
  });
  readonly progressText = computed(() => {
    const s = this.syncing();
    if (!s) return '';
    return s.total > 0 ? `Reading… ${s.done} of ${s.total} new messages` : 'Searching Gmail…';
  });

  readonly stamp = (iso: string) => STAMP.format(new Date(iso));

  constructor() {
    scaffoldTitle(() => 'Settings');
    let timer: ReturnType<typeof setTimeout> | undefined;
    effect(() => {
      clearTimeout(timer);
      if (this.syncing()) timer = setTimeout(() => this.status.reload(), POLL_MS);
    });
    inject(DestroyRef).onDestroy(() => clearTimeout(timer));
  }

  syncNow(): void {
    this.busy.set(true);
    this.problem.set(null);
    this.api.syncNow().subscribe({
      next: () => {
        this.busy.set(false);
        this.status.reload();
      },
      error: (e: unknown) => {
        this.busy.set(false);
        this.problem.set(said(e, 'Could not start reading.'));
      },
    });
  }
}
