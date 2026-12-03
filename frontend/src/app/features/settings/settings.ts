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
import { HttpErrorResponse, httpResource } from '@angular/common/http';
import { MatButtonModule } from '@angular/material/button';
import { MatCardModule } from '@angular/material/card';
import { MatProgressBarModule } from '@angular/material/progress-bar';

import { BUILD_INFO } from '../../build-info';
import { LoadState } from '../../shared/load-state';
import { AlertsStatus, GmailStatus } from '../../models';
import { TravelApi } from '../../travel-api';

/** How often the status is asked for while a read runs. */
const POLL_MS = 2000;

const STAMP = new Intl.DateTimeFormat('en-GB', {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
});

/** The server's own sentence for a refusal, else a fallback. */
function said(e: unknown, fallback: string): string {
  if (e instanceof HttpErrorResponse) {
    const body: unknown = e.error;
    if (typeof body === 'object' && body !== null && 'error' in body) {
      const text: unknown = body.error;
      if (typeof text === 'string') return text;
    }
  }
  return fallback;
}

/** The Gmail link and its reading, and where alerts go. */
@Component({
  selector: 'app-settings',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [DecimalPipe, MatButtonModule, MatCardModule, MatProgressBarModule, LoadState],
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
