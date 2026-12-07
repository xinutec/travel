import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { httpResource } from '@angular/common/http';
import { DOCUMENT, NgTemplateOutlet } from '@angular/common';
import { RouterLink } from '@angular/router';
import { MatButtonModule } from '@angular/material/button';
import { MatCardModule } from '@angular/material/card';
import { MatIconModule } from '@angular/material/icon';
import { Dialogs } from '@xinutec/ui-scaffold';

import { Call, GmailStatus, Kind, Leg, Morning, When } from '../../models';
import { keep, kept } from '../../kept';
import { LoadState } from '../../shared/load-state';
import { DayStrip } from './day-strip';
import { MorningCard } from './morning-card';
import { NextUp } from './next-up';
import { TicketSheet } from './ticket-sheet';
import { arrivesAt, clockIn, clockOf, dayKey, dayOf, isCancelled, isPast, isStale, minutesLate } from '../../when';

/** How one end of a leg runs, as its card says it. */
interface Running {
  /** The expected time differs from the booked one. */
  moved: boolean;
  /** The expected clock time, in the booked time's zone. */
  expected: string | null;
  /** "45 min late", "3 min early". */
  late: string;
  track: string | null;
  /** The platform is not the timetabled one. */
  trackChanged: boolean;
}

function running(call: Call | null | undefined, zone: string | null): Running | null {
  if (!call) return null;
  const late = minutesLate(call);
  return {
    moved: !!late,
    expected: call.expected ? clockIn(call.expected, zone) : null,
    late: late === null ? '' : late > 0 ? `${late} min late` : `${-late} min early`,
    track: call.track,
    trackChanged: !!call.track && !!call.scheduled_track && call.track !== call.scheduled_track,
  };
}

/** Legs that start on one day. */
interface Day {
  key: string;
  label: string;
  legs: Leg[];
}

/**
 * Legs grouped by the day they start, one group per day whatever order they
 * came in, days in date order (undated last). `newestFirst` reverses the days,
 * for what is past.
 */
function byDay(legs: Leg[], newestFirst = false): Day[] {
  const days = new Map<string, Day>();
  for (const leg of legs) {
    const key = dayKey(leg);
    const day = days.get(key);
    if (day) day.legs.push(leg);
    else days.set(key, { key, label: dayOf(leg.starts) || 'Date unknown', legs: [leg] });
  }
  const order = (d: Day) => d.key || '\uffff';
  const sorted = [...days.values()].sort((a, b) => order(a).localeCompare(order(b)));
  return newestFirst ? sorted.filter((d) => d.key).reverse().concat(sorted.filter((d) => !d.key)) : sorted;
}

const CLOCK = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });

/** How often the itinerary is asked for again while the page is on screen. */
const REFRESH_MS = 2 * 60_000;

const ICON: Record<Kind, string> = {
  train: 'train',
  bus: 'directions_bus',
  flight: 'flight',
  lodging: 'hotel',
  event: 'event',
  ticket: 'confirmation_number',
  other: 'bookmark',
};

/** Every leg, stay and event, upcoming first; what is over on request. */
@Component({
  selector: 'app-trips',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    NgTemplateOutlet,
    RouterLink,
    MatButtonModule,
    MatCardModule,
    MatIconModule,
    LoadState,
    NextUp,
    DayStrip,
    MorningCard,
  ],
  templateUrl: './trips.html',
  styleUrl: './trips.scss',
})
export class Trips {
  readonly legs = httpResource<Leg[]>(() => '/api/itinerary', { defaultValue: [] });
  readonly status = httpResource<GmailStatus>(() => '/api/gmail');
  /** The working morning, while the server plans one; live, never kept offline. */
  readonly morning = httpResource<Morning | null>(() => '/api/morning', { defaultValue: null });
  /** The morning to show: none offline, where the request fails (and a failed
   *  resource's value throws). */
  readonly morningShown = computed(() => (this.morning.hasValue() ? this.morning.value() : null));
  readonly showPast = signal(false);

  /** The reader's now, a minute at a time, so the countdown moves. */
  readonly now = signal(new Date());
  /** The last itinerary this phone loaded, for when it cannot load one now. */
  private readonly lastSeen = kept('itinerary', (v): v is Leg[] =>
    Array.isArray(v) && v.every((l) => typeof l === 'object' && l !== null && 'starts' in l && 'tickets' in l),
  );
  /** The answer, when there is one. A failed resource's `value()` throws,
   *  and one throwing binding stops the whole screen. */
  readonly answer = computed(() => {
    const s = this.legs.status();
    return s === 'resolved' || s === 'reloading' || s === 'local' ? this.legs.value() : null;
  });
  /** The legs: the answer, else what was last loaded (while loading, or
   *  when loading failed, as offline). */
  readonly loaded = computed(() => this.answer() ?? this.lastSeen?.value ?? []);
  /** Shown from what was kept because loading failed. */
  readonly offline = computed(() => !!this.legs.error() && !!this.lastSeen);
  readonly lastSeenAt = this.lastSeen?.at ?? null;
  /**
   * Whole days: today's, and any with a leg still to come. A leg running late
   * is past by its timetable while you are still on it, so a day is not split.
   */
  readonly upcoming = computed(() => byDay(this.loaded()).filter((d) => !this.over(d)));
  /** Newest first: the trip just taken is the one looked for. */
  readonly past = computed(() => byDay(this.loaded(), true).filter((d) => this.over(d)));
  readonly unlinked = computed(() => this.status.hasValue() && !this.status.value().linked);

  private readonly dialogs = inject(Dialogs);

  readonly icon = (k: Kind) => ICON[k];

  /** The leg's tickets, full screen. */
  openTicket(leg: Leg): void {
    this.dialogs.open(TicketSheet, {
      data: leg,
      width: '100vw',
      maxWidth: '100vw',
      height: '100dvh',
      panelClass: 'ticket-sheet',
      autoFocus: false,
    });
  }
  /** Today as a day key (`YYYY-MM-DD`), on the reader's calendar. */
  readonly today = computed(() => {
    const n = this.now();
    return `${n.getFullYear()}-${String(n.getMonth() + 1).padStart(2, '0')}-${String(n.getDate()).padStart(2, '0')}`;
  });
  readonly clock = (d: Date) => CLOCK.format(d);

  /** A day is over when it is not today and every leg on it has ended. */
  private over(day: Day): boolean {
    return day.key !== this.today() && day.legs.every((l) => isPast(l, this.now()));
  }

  constructor() {
    // Each answer is kept for the next time there is none.
    effect(() => {
      const legs = this.answer();
      if (legs) keep('itinerary', legs);
    });
    // The server looks trains up every two minutes near the time: while the
    // page is on screen it asks again as often, and at once on coming back.
    const doc = inject(DOCUMENT);
    let asked = Date.now();
    const refresh = () => {
      if (doc.visibilityState !== 'visible' || Date.now() - asked < REFRESH_MS) return;
      asked = Date.now();
      this.legs.reload();
      this.morning.reload();
    };
    const tick = setInterval(() => {
      this.now.set(new Date());
      refresh();
    }, 60_000);
    doc.addEventListener('visibilitychange', refresh);
    inject(DestroyRef).onDestroy(() => {
      clearInterval(tick);
      doc.removeEventListener('visibilitychange', refresh);
    });
  }
  readonly clockOf = clockOf;
  readonly isCancelled = isCancelled;
  readonly isPast = isPast;
  /** Past legs shown in full: by default a past leg is one line. */
  private readonly opened = signal(new Set<string>());
  private legId = (leg: Leg) => `${leg.kind}|${leg.reference ?? ''}|${leg.starts.utc ?? leg.starts.local ?? ''}`;
  readonly isOpen = (leg: Leg) => this.opened().has(this.legId(leg));
  toggle(leg: Leg): void {
    const id = this.legId(leg);
    this.opened.update((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }
  /** A past leg in a line, what matters first, so a narrow screen cuts the
   *  route, not the time: "ICE 9590 · arrived 15:11 · Karlsruhe Hbf → Paris Est". */
  readonly doneLine = (leg: Leg): string => {
    const name = leg.name ?? leg.provider ?? leg.kind;
    if (leg.kind === 'lodging') return `${name} · stayed`;
    const way = leg.from && leg.to ? ` · ${leg.from.name} → ${leg.to.name}` : '';
    if (isCancelled(leg)) return `${name} · cancelled${way}`;
    const end = arrivesAt(leg);
    const at = end ? clockIn(end, leg.ends.zone) : '';
    return `${name}${at ? ` · arrived ${at}` : ''}${way}`;
  };

  readonly isStale = isStale;
  readonly running = running;
  readonly asDate = (iso: string) => new Date(iso);
  /** One end of a stay: "Thu 7 Mar, 15:00", or the day alone. */
  readonly stayEnd = (w: When): string => {
    const day = dayOf(w);
    const time = clockOf(w);
    return day && time ? `${day}, ${time}` : day;
  };
}
