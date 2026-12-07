import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';

import { Catch, Commute } from '../../models';

const CLOCK = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });

/**
 * The commute, either way, as the server last planned it while the owner was
 * where it starts: when to leave for which train, and when that is at the
 * other end. Shown only while the server keeps planning it; nothing here
 * decides.
 */
@Component({
  selector: 'app-commute-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatCardModule],
  templateUrl: './commute-card.html',
  styleUrl: './commute-card.scss',
})
export class CommuteCard {
  readonly commute = input.required<Commute>();
  readonly now = input.required<Date>();

  readonly first = computed(() => this.commute().catches.at(0) ?? null);
  readonly others = computed(() => this.commute().catches.slice(1));

  readonly clock = (iso: string) => CLOCK.format(new Date(iso));

  /** The card's kicker: which way at the start, then how far along. */
  readonly kicker = computed(() => {
    const c = this.commute();
    switch (c.phase) {
      case 'way':
        return `On the way to ${c.station}`;
      case 'station':
        return `At ${c.station}`;
      case 'aboard':
        return `On the ${this.first()?.line ?? 'train'}`;
      default:
        return c.bound === 'work' ? 'This morning' : 'Going home';
    }
  });

  /** Aboard: "Home at", "At work at". */
  readonly arrival = computed(() => (this.commute().bound === 'work' ? 'At work at' : 'Home at'));

  /** "at work 09:05", "home at 20:05". */
  readonly there = (c: Catch): string =>
    this.commute().bound === 'work' ? `at work ${this.clock(c.arrives)}` : `home at ${this.clock(c.arrives)}`;

  /** "Leave now", or "Leave by 08:10". */
  readonly leave = (c: Catch): string =>
    new Date(c.leave_by) <= this.now() ? 'Leave now' : `Leave by ${this.clock(c.leave_by)}`;

  /** "Walk to Example Park: 12–14 min", most days to four in five. Your own
   *  walks need no saying; TfL's stand-in does, as it is not yours. */
  readonly walk = computed(() => {
    const w = this.commute().walk;
    const most = Math.round(w.median_min);
    const atMost = Math.round(w.p80_min);
    const span = most === atMost ? `${most} min` : `${most}–${atMost} min`;
    const from = w.source === 'health' ? '' : ' · TfL’s estimate';
    return `Walk to ${this.commute().station}: ${span}${from}`;
  });
}
