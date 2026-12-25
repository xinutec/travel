import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { httpResource } from '@angular/common/http';
import { RouterLink } from '@angular/router';
import { MatButtonModule } from '@angular/material/button';
import { MatIconModule } from '@angular/material/icon';
import { ScaffoldActions, scaffoldTitle } from '@xinutec/ui-scaffold';

import { Itinerary } from '../../itinerary';
import { GmailStatus, Unread } from '../../models';
import { legId, legName } from '../../names';
import { LoadState } from '../../shared/load-state';
import { TripStrokes } from '../../shared/trip-strokes';
import { isRide } from '../../timeline';
import { Trip, isOver, strokes } from '../../trips';
import { clockIn, dayIn, daysFrom, isPast, isStale, span } from '../../when';
import { Tickets } from '../ticket/tickets';
import { MomentView } from './moment-view';
import { TripCard } from './trip-card';

/** A failed reading is worth a word on the home screen for this many days. */
const UNREAD_DAYS = 14;

/** The one screen: what matters now, then what is booked, then what is past. */
@Component({
  selector: 'app-home',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    RouterLink,
    MatButtonModule,
    MatIconModule,
    ScaffoldActions,
    LoadState,
    MomentView,
    TripCard,
    TripStrokes,
  ],
  templateUrl: './home.html',
  styleUrl: './home.scss',
})
export class Home {
  readonly it = inject(Itinerary);
  readonly tickets = inject(Tickets);
  private readonly gmail = httpResource<GmailStatus>(() => '/api/gmail');
  private readonly unread = httpResource<Unread[]>(() => '/api/unread');

  private readonly today = computed(() => dayIn(this.it.now(), this.it.reader));
  readonly moment = this.it.moment;

  /** When the trip's trains still to come were last looked up, if that has
   *  stopped. */
  readonly staleSince = computed(() => {
    const [now, reader] = [this.it.now(), this.it.reader];
    const old = (this.moment().trip?.legs ?? [])
      .filter((l) => isRide(l) && !isPast(l, now, reader) && isStale(l, now))
      .map((l) => l.status?.checked_at ?? '')
      .sort();
    return old.length ? clockIn(old[0], reader) : null;
  });
  readonly offlineSince = computed(() => {
    const at = this.it.offlineSince();
    if (!at) return null;
    const day = dayIn(at, this.it.reader);
    const time = clockIn(at, this.it.reader);
    return day === this.today() ? time : `${time} on ${span(day, day, this.today())}`;
  });

  /** What is booked; one booking alone needs no card while it is the moment. */
  readonly upcoming = computed(() =>
    this.it
      .trips()
      .filter((t) => !isOver(t, this.it.now(), this.it.reader))
      .filter((t) => t.legs.length > 1 || t !== this.moment().trip),
  );
  /** What is over, newest first. */
  readonly past = computed(() =>
    this.it
      .trips()
      .filter((t) => isOver(t, this.it.now(), this.it.reader))
      .reverse(),
  );
  readonly dates = (trip: Trip) => span(trip.first, trip.last, this.today());
  readonly strokes = strokes;

  readonly unlinked = computed(() => this.gmail.hasValue() && !this.gmail.value().linked);
  /** A booking email of late that could not be read. */
  readonly unreadable = computed(
    () =>
      this.unread.hasValue() &&
      this.unread
        .value()
        .some((m) => m.error && daysFrom(dayIn(m.received_at, this.it.reader), this.today()) <= UNREAD_DAYS),
  );

  readonly legId = legId;
  readonly legName = legName;

  constructor() {
    scaffoldTitle(() => this.moment().title);
  }
}
