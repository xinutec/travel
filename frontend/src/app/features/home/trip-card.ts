import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { RouterLink } from '@angular/router';
import { MatCardModule } from '@angular/material/card';
import { MatRippleModule } from '@angular/material/core';

import { TripStrokes } from '../../shared/trip-strokes';
import { Trip, beginning, strokes } from '../../trips';
import { dayIn, span } from '../../when';

/** A trip ahead or under way: when, where, how it begins, and its line. */
@Component({
  selector: 'app-trip-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RouterLink, MatCardModule, MatRippleModule, TripStrokes],
  templateUrl: './trip-card.html',
  styleUrl: './trip-card.scss',
})
export class TripCard {
  readonly trip = input.required<Trip>();
  readonly now = input.required<Date>();
  readonly reader = input.required<string>();

  private readonly today = computed(() => dayIn(this.now(), this.reader()));
  readonly dates = computed(() => span(this.trip().first, this.trip().last, this.today()));
  /** How it begins, until it has. */
  readonly begins = computed(() =>
    this.trip().first > this.today() ? beginning(this.trip(), this.reader()) : 'The whole trip',
  );
  readonly line = computed(() => strokes(this.trip()));
}
