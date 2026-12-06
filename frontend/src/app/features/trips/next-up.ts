import { ChangeDetectionStrategy, Component, computed, effect, inject, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';
import { Leave, Walk } from '../../models';
import { WalkSketch } from './walk-sketch';

import { Leg } from '../../models';
import { Here } from '../../here';
import { fits, next, riding, until } from '../../timeline';
import { arrivesAt, leavesAt } from '../../when';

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
  imports: [MatCardModule, WalkSketch],
  templateUrl: './next-up.html',
  styleUrl: './next-up.scss',
})
export class NextUp {
  readonly legs = input.required<Leg[]>();
  /** The reader's now; ticks in the parent so the countdown moves. */
  readonly now = input.required<Date>();
  /** The legs are the server's fresh answer: it decides whether you are at
   *  the station. Offline (a kept copy), the device's own location stands in. */
  readonly live = input(true);

  private readonly here = inject(Here);

  /** The train you are on: while it runs, the card is about it. */
  readonly ride = computed(() => riding(this.legs(), this.now()));
  /** The device's own fix, offline only (see `live`). */
  readonly deviceFix = computed(() => (this.live() ? null : this.here.fix()));
  readonly up = computed(() => next(this.legs(), this.now(), this.deviceFix()));
  /** "Walk 11 min (734 m) from Paris Est · via Rue d'Alsace, with stairs". */
  readonly walkSays = (w: Walk): string => {
    const via = w.via.length ? ` · via ${w.via.slice(0, 2).join(', ')}` : '';
    const stairs = w.stairs ? (via ? ', with stairs' : ' · with stairs') : '';
    return `Walk ${w.minutes} min (${w.metres} m) from ${w.from}${via}${stairs}`;
  };

  constructor() {
    // The device's location only offline, and only while a departure is
    // near: online the server knows (OwnTracks), and a Mac at home must
    // never count as where you are.
    effect(() => {
      const n = next(this.legs(), this.now());
      const soon = n && n.at.getTime() - this.now().getTime() < WATCH_BEFORE_MS;
      if (soon && !this.live()) this.here.start();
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
  /** When to set off from where you are, as the server planned it (hourly the
   *  day before, closely near the time): by public transport, and by car. A
   *  plan made well ahead is said as "about". */
  readonly leaving = computed(() => {
    const n = this.up();
    const l = n && !n.here ? n.leg.leave : null;
    if (!l) return null;
    const now = this.now().getTime();
    const at = new Date(l.at);
    const roughly = at.getTime() - now > 3 * 3_600_000 ? 'about ' : 'at ';
    const when = at.getTime() <= now ? 'Leave now' : `Leave ${roughly}${CLOCK.format(at)}`;
    const arrive = (t: string | null) => (t ? ` · arrive ${CLOCK.format(new Date(t))}` : '');
    const then = l.then.length ? `, then ${l.then.join(', then ')}` : '';
    const way = l.ride ? `${l.ride.line} at ${CLOCK.format(new Date(l.ride.at))} from ${l.ride.from}${then}` : 'On foot';
    const car = l.by_car ? new Date(l.by_car) : null;
    return {
      transit: `${when}${arrive(l.arrives)}`,
      way,
      car:
        car && car.getTime() > now
          ? `By car: leave ${roughly}${CLOCK.format(car)}${arrive(l.car_arrives)}`
          : null,
    };
  });
  /** "Metropolitan at 18:35 from King's Cross St. Pancras, then Bus 182". */
  readonly wayOf = (w: Leave): string => {
    const then = w.then.length ? `, then ${w.then.join(', then ')}` : '';
    return w.ride ? `${w.ride.line} at ${CLOCK.format(new Date(w.ride.at))} from ${w.ride.from}${then}` : 'On foot';
  };
  readonly homeBy = (w: Leave): string => (w.arrives ? CLOCK.format(new Date(w.arrives)) : '');
  readonly carHome = (w: Leave): string | null =>
    w.car_arrives ? `By car: home by ${CLOCK.format(new Date(w.car_arrives))}` : null;

  /** After a journey's last train, the way home: from its arrival until
   *  the server's `until`, before whatever comes next (maybe days away). */
  readonly homeward = computed(() => {
    const now = this.now().getTime();
    const done = this.legs()
      .filter((l) => l.home_way?.until && now < Date.parse(l.home_way.until))
      .filter((l) => {
        const end = arrivesAt(l);
        return end && Date.parse(end) <= now;
      })
      .at(-1);
    return done?.home_way ?? null;
  });

  readonly departs = computed(() => {
    const n = this.up();
    const u = n && leavesAt(n.leg);
    return u ? CLOCK.format(new Date(u)) : '';
  });
}
