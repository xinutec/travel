import { ChangeDetectionStrategy, Component, computed, signal } from '@angular/core';
import { httpResource } from '@angular/common/http';
import { NgTemplateOutlet } from '@angular/common';
import { RouterLink } from '@angular/router';
import { MatButtonModule } from '@angular/material/button';
import { MatCardModule } from '@angular/material/card';
import { MatIconModule } from '@angular/material/icon';
import { MatProgressBarModule } from '@angular/material/progress-bar';

import { GmailStatus, Kind, Leg } from '../../models';
import { clockOf, dayKey, dayOf, isPast } from '../../when';

/** Legs that start on one day. */
interface Day {
  key: string;
  label: string;
  legs: Leg[];
}

function byDay(legs: Leg[]): Day[] {
  const days: Day[] = [];
  for (const leg of legs) {
    const key = dayKey(leg);
    const last = days.at(-1);
    if (last?.key === key) last.legs.push(leg);
    else days.push({ key, label: dayOf(leg.starts) || 'Date unknown', legs: [leg] });
  }
  return days;
}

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
  imports: [NgTemplateOutlet, RouterLink, MatButtonModule, MatCardModule, MatIconModule, MatProgressBarModule],
  templateUrl: './trips.html',
  styleUrl: './trips.scss',
})
export class Trips {
  readonly legs = httpResource<Leg[]>(() => '/api/itinerary', { defaultValue: [] });
  readonly status = httpResource<GmailStatus>(() => '/api/gmail');
  readonly showPast = signal(false);

  private readonly now = new Date();
  readonly upcoming = computed(() =>
    byDay(this.legs.value().filter((l) => !isPast(l, this.now))),
  );
  /** Newest first: the trip just taken is the one looked for. */
  readonly past = computed(() =>
    byDay(
      this.legs
        .value()
        .filter((l) => isPast(l, this.now))
        .reverse(),
    ),
  );
  readonly unlinked = computed(() => this.status.hasValue() && !this.status.value().linked);

  readonly icon = (k: Kind) => ICON[k];
  readonly clockOf = clockOf;
}
