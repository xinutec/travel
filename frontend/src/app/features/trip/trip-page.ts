import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { RouterLink } from '@angular/router';
import { MatButtonModule } from '@angular/material/button';
import { MatIconModule } from '@angular/material/icon';
import { ScaffoldActions, scaffoldTitle } from '@xinutec/ui-scaffold';

import { Itinerary } from '../../itinerary';
import { dayLine, daysOf } from '../../line';
import { DayLine } from '../../shared/day-line';
import { LoadState } from '../../shared/load-state';
import { isOver } from '../../trips';
import { dayIn, longDay } from '../../when';

/** One trip whole: each of its days as a line, every booking with its details
 *  and its ticket. */
@Component({
  selector: 'app-trip-page',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RouterLink, MatButtonModule, MatIconModule, ScaffoldActions, DayLine, LoadState],
  templateUrl: './trip-page.html',
  styleUrl: './trip-page.scss',
})
export class TripPage {
  readonly it = inject(Itinerary);
  /** The trip's id, from the route. */
  readonly id = input.required<string>();

  readonly trip = computed(() => this.it.trips().find((t) => t.id === this.id()) ?? null);
  /** Under way: only then is part of it behind you. */
  readonly underWay = computed(() => {
    const trip = this.trip();
    return !!trip && !isOver(trip, this.it.now(), this.it.reader);
  });
  readonly days = computed(() => {
    const [trip, now, reader] = [this.trip(), this.it.now(), this.it.reader];
    if (!trip) return [];
    return daysOf(trip.legs, reader).map((day) => ({
      day,
      name: longDay(day, dayIn(now, reader)),
      rows: dayLine(trip.legs, day, now, reader),
    }));
  });

  constructor() {
    scaffoldTitle(() => this.trip()?.title ?? 'Trip');
  }
}
