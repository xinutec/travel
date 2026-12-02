import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';

import { Leg } from '../../models';
import { next, until } from '../../timeline';

const CLOCK = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
const DAY = new Intl.DateTimeFormat('en-GB', { weekday: 'long' });

/** The one thing to know now: where to be, by when, and how long until then. */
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

  readonly up = computed(() => next(this.legs(), this.now()));
  readonly when = computed(() => {
    const n = this.up();
    if (!n) return '';
    const today = new Date(this.now());
    const day = new Date(n.beThere);
    const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();
    const tomorrow = new Date(today);
    tomorrow.setDate(today.getDate() + 1);
    return sameDay(day, today) ? 'today' : sameDay(day, tomorrow) ? 'tomorrow' : DAY.format(day);
  });
  readonly clock = (d: Date) => CLOCK.format(d);
  readonly countdown = computed(() => {
    const n = this.up();
    return n ? until(n.beThere, this.now()) : '';
  });
  readonly departs = computed(() => {
    const u = this.up()?.leg.starts.utc;
    return u ? CLOCK.format(new Date(u)) : '';
  });
}
