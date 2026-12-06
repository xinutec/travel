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
import { MatFormFieldModule } from '@angular/material/form-field';
import { MatInputModule } from '@angular/material/input';
import { MatProgressBarModule } from '@angular/material/progress-bar';

import { BUILD_INFO } from '../../build-info';
import { LoadState } from '../../shared/load-state';
import { AlertsStatus, GmailStatus, Home } from '../../models';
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

/** The Gmail link and its reading, where alerts go, and home. */
@Component({
  selector: 'app-settings',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    DecimalPipe,
    MatButtonModule,
    MatCardModule,
    MatFormFieldModule,
    MatInputModule,
    MatProgressBarModule,
    LoadState,
  ],
  templateUrl: './settings.html',
  styleUrl: './settings.scss',
})
export class Settings {
  private readonly api = inject(TravelApi);

  readonly build = BUILD_INFO;
  readonly status = httpResource<GmailStatus>(() => '/api/gmail');
  readonly alerts = httpResource<AlertsStatus>(() => '/api/alerts');
  readonly home = httpResource<Home | null>(() => '/api/home');
  /** Picking a home: shown when none is set, or on "Change". */
  readonly picking = signal(false);
  /** Editing home's name, its place kept. */
  readonly renaming = signal(false);
  readonly found = signal<Home[] | null>(null);
  readonly homeBusy = signal(false);
  readonly homeProblem = signal<string | null>(null);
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

  /** Looks an address up on the server, for picking. */
  search(q: string): void {
    if (q.trim().length < 3) return;
    this.homeBusy.set(true);
    this.homeProblem.set(null);
    this.api.places(q.trim()).subscribe({
      next: (places) => {
        this.found.set(places);
        this.homeBusy.set(false);
      },
      error: (e: unknown) => {
        this.homeProblem.set(said(e, 'Could not search for that address.'));
        this.homeBusy.set(false);
      },
    });
  }

  pick(place: Home): void {
    this.homeBusy.set(true);
    this.homeProblem.set(null);
    this.api.setHome(place).subscribe({
      next: () => {
        this.picking.set(false);
        this.found.set(null);
        this.homeBusy.set(false);
        this.home.reload();
      },
      error: (e: unknown) => {
        this.homeProblem.set(said(e, 'Could not set home.'));
        this.homeBusy.set(false);
      },
    });
  }

  /** Gives home another name, its place kept ("59 Example Road"). */
  rename(home: Home, label: string): void {
    if (!label.trim()) return;
    this.homeBusy.set(true);
    this.homeProblem.set(null);
    this.api.setHome({ ...home, label: label.trim() }).subscribe({
      next: () => {
        this.renaming.set(false);
        this.homeBusy.set(false);
        this.home.reload();
      },
      error: (e: unknown) => {
        this.homeProblem.set(said(e, 'Could not rename home.'));
        this.homeBusy.set(false);
      },
    });
  }

  /** Home where the phone is now: exact, where an address search is not. */
  homeHere(): void {
    this.homeBusy.set(true);
    this.homeProblem.set(null);
    this.api.homeHere().subscribe({
      next: () => {
        this.picking.set(false);
        this.found.set(null);
        this.homeBusy.set(false);
        this.home.reload();
      },
      error: (e: unknown) => {
        this.homeProblem.set(said(e, 'Could not set home here.'));
        this.homeBusy.set(false);
      },
    });
  }

  clearHome(): void {
    this.homeBusy.set(true);
    this.homeProblem.set(null);
    this.api.clearHome().subscribe({
      next: () => {
        this.homeBusy.set(false);
        this.home.reload();
      },
      error: (e: unknown) => {
        this.homeProblem.set(said(e, 'Could not clear home.'));
        this.homeBusy.set(false);
      },
    });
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
