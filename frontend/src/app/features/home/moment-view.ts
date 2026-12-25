import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { MatIconModule } from '@angular/material/icon';

import { ahead, below, dayLine } from '../../line';
import { Moment } from '../../moment';
import { legName } from '../../names';
import { BigAnswer } from '../../shared/big-answer';
import { DayLine } from '../../shared/day-line';
import { WalkSketch } from '../../shared/walk-sketch';
import { WayTrack } from '../../shared/way-track';
import { Fix } from '../../timeline';
import { clockAt, dayIn, daysFrom } from '../../when';
import { TicketCard } from '../ticket/ticket-card';
import { Tickets } from '../ticket/tickets';
import { ChangeCard } from './change-card';
import { CommuteMore } from './commute-more';

/** One moment on the screen: its answer, and what belongs under it. */
@Component({
  selector: 'app-moment',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    MatButtonModule,
    MatIconModule,
    BigAnswer,
    ChangeCard,
    CommuteMore,
    DayLine,
    TicketCard,
    WalkSketch,
    WayTrack,
  ],
  templateUrl: './moment-view.html',
  styleUrl: './moment-view.scss',
})
export class MomentView {
  readonly moment = input.required<Moment>();
  readonly now = input.required<Date>();
  readonly reader = input.required<string>();
  /** The device's own fix, for the walk; only when the app is asked for it. */
  readonly fix = input<Fix | null>(null);

  readonly tickets = inject(Tickets);
  readonly legName = legName;

  /** What is still ahead on the moment's day, below what is said already. */
  readonly rows = computed(() => {
    const { trip, day, after } = this.moment();
    if (!trip || !day) return [];
    const rows = dayLine(trip.legs, day, this.now(), this.reader());
    return after ? below(rows, after) : ahead(rows);
  });

  /** The trip's rides of today and tomorrow that their operator cancelled. */
  readonly cancelled = computed(() => {
    const [now, reader] = [this.now(), this.reader()];
    return (this.moment().trip?.legs ?? [])
      .filter((l) => {
        const leaves = l.status?.cancelled ? l.starts.utc : null;
        return !!leaves && new Date(leaves) > now && daysFrom(dayIn(now, reader), dayIn(leaves, reader)) <= 1;
      })
      .map((l) => `${legName(l)} at ${clockAt(l.starts, null, reader).time} is cancelled`);
  });
}
