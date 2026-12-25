import { ChangeDetectionStrategy, Component, computed, inject, input, signal } from '@angular/core';
import { ViewportScroller } from '@angular/common';
import { MatButtonModule } from '@angular/material/button';
import { MatIconModule } from '@angular/material/icon';
import { scaffoldTitle } from '@xinutec/ui-scaffold';

import { Itinerary } from '../../itinerary';
import { LoadState } from '../../shared/load-state';
import { stepsOf } from '../../walk-through';
import { clockIn, dayIn, longDay } from '../../when';
import { MomentView } from '../home/moment-view';

/** A trip walked through screen by screen, as the home screen shows it when the
 *  time comes: how it will go, or went. */
@Component({
  selector: 'app-walk-page',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule, MatIconModule, LoadState, MomentView],
  templateUrl: './walk-page.html',
  styleUrl: './walk-page.scss',
  host: { '(document:keydown.arrowleft)': 'go(-1)', '(document:keydown.arrowright)': 'go(1)' },
})
export class WalkPage {
  readonly it = inject(Itinerary);
  private readonly scroller = inject(ViewportScroller);
  /** The trip's id, from the route. */
  readonly id = input.required<string>();

  readonly steps = computed(() => {
    const trip = this.it.trips().find((t) => t.id === this.id());
    return trip ? stepsOf(trip, this.it.reader) : [];
  });
  readonly index = signal(0);
  readonly step = computed(() => this.steps().at(this.index()) ?? null);
  /** "Friday 8 March, 11:40", on the clock there. */
  readonly when = computed(() => {
    const s = this.step();
    return s && `${longDay(dayIn(s.at, s.reader), dayIn(this.it.now(), this.it.reader))}, ${clockIn(s.at, s.reader)}`;
  });

  constructor() {
    scaffoldTitle(() => this.step()?.moment.title ?? 'Trip');
  }

  go(by: number): void {
    const to = this.index() + by;
    if (to < 0 || to >= this.steps().length) return;
    this.index.set(to);
    this.scroller.scrollToPosition([0, 0]);
  }
}
