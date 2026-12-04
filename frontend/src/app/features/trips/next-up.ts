import { ChangeDetectionStrategy, Component, computed, effect, inject, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';

import { Leg } from '../../models';
import { Here } from '../../here';
import { fits, next, riding, until } from '../../timeline';
import { leavesAt } from '../../when';

const CLOCK = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
const DAY = new Intl.DateTimeFormat('en-GB', { weekday: 'long' });

/** How long before the next deadline the phone's location is watched. */
const WATCH_BEFORE_MS = 6 * 3_600_000;

/**
 * The one thing to know now: on a train, where and when it arrives; otherwise
 * where to be next, by when, and how long until then.
 */
@Component({
  selector: 'app-next-up',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatCardModule],
  templateUrl: './next-up.html',
  styleUrl: './next-up.scss',
})
export class NextUp {
  readonly legs = input.required<Leg[]>();
  /** The reader's now; ticks in the parent so the countdown moves. */
  readonly now = input.required<Date>();

  private readonly here = inject(Here);

  /** The train you are on: while it runs, the card is about it. */
  readonly ride = computed(() => riding(this.legs(), this.now()));
  readonly up = computed(() => next(this.legs(), this.now(), this.here.fix()));

  constructor() {
    // Location only while a departure is near: nobody needs to be found at a
    // station days ahead.
    effect(() => {
      const n = next(this.legs(), this.now());
      const soon = n && n.at.getTime() - this.now().getTime() < WATCH_BEFORE_MS;
      if (soon) this.here.start();
      else this.here.stop();
    });
  }
  readonly when = computed(() => {
    const n = this.up();
    if (!n) return '';
    const today = new Date(this.now());
    const day = new Date(n.at);
    const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();
    const tomorrow = new Date(today);
    tomorrow.setDate(today.getDate() + 1);
    return sameDay(day, today) ? 'today' : sameDay(day, tomorrow) ? 'tomorrow' : DAY.format(day);
  });
  readonly clock = (d: Date) => CLOCK.format(d);
  readonly until = (d: Date) => until(d, this.now());
  readonly fits = fits;
  readonly countdown = computed(() => {
    const n = this.up();
    return n ? until(n.at, this.now()) : '';
  });
  /** When to set off from where you are, as the server planned it near the
   *  time; only while being at the station is still ahead. */
  readonly leaving = computed(() => {
    const n = this.up();
    const l = n && !n.here && n.stage === 'arrive' ? n.leg.leave : null;
    if (!l) return null;
    const at = new Date(l.at);
    const when = at.getTime() <= this.now().getTime() ? 'Leave now' : `Leave at ${CLOCK.format(at)}`;
    const way = l.ride ? `${l.ride.line} at ${CLOCK.format(new Date(l.ride.at))} from ${l.ride.from}` : 'on foot';
    return `${when} · ${way}`;
  });
  readonly departs = computed(() => {
    const n = this.up();
    const u = n && leavesAt(n.leg);
    return u ? CLOCK.format(new Date(u)) : '';
  });
}
