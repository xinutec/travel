import {
  DOCUMENT,
  DestroyRef,
  Injectable,
  Signal,
  computed,
  effect,
  inject,
  linkedSignal,
  signal,
  untracked,
} from '@angular/core';
import { HttpResourceRef, httpResource } from '@angular/common/http';

import { Here } from './here';
import { Kept, keep, kept } from './kept';
import { Commute, Leg } from './models';
import { momentOf } from './moment';
import { next } from './timeline';
import { tripsOf } from './trips';
import { readerZone } from './when';

/** How often the server is asked again while the app is on screen. */
const REFRESH_MS = 2 * 60_000;
/** An answer older than this was not given now: a few refreshes have failed. */
const FRESH_MS = 5 * 60_000;
/** The first screen waits this long for the commute, which may be what it is
 *  about; on a poor signal it goes on without. */
const PATIENCE_MS = 1_200;
/** How long before a departure the device's own location is watched. */
const WATCH_BEFORE_MS = 6 * 3_600_000;

const isLegs = (v: unknown): v is Leg[] =>
  Array.isArray(v) &&
  v.every((l) => typeof l === 'object' && l !== null && 'starts' in l && 'tickets' in l && 'trip' in l);
const isCommute = (v: unknown): v is Commute | null =>
  v === null || (typeof v === 'object' && 'catches' in v && 'phase' in v);

/**
 * The newest answer, else the copy this phone kept of the last one. It is dated
 * by the server: with no signal the service worker answers from its cache as if
 * online, and only the date tells. Call it where an effect may be made.
 */
function lasting<T>(name: string, from: HttpResourceRef<T | undefined>, is: (v: unknown) => v is T): Signal<Kept<T> | null> {
  const value = computed(() => (from.hasValue() ? from.value() : undefined));
  const answer = computed<Kept<T> | null>(() => {
    const v = value();
    if (v === undefined) return null;
    // Dated once, as it arrives: asking again must not make it newer.
    const date = untracked(from.headers)?.get('date');
    return { value: v, at: date ? new Date(date) : new Date() };
  });
  effect(() => {
    const a = answer();
    if (a) keep(name, a);
  });
  return linkedSignal<Kept<T> | null, Kept<T> | null>({
    source: answer,
    computation: (a, before) => a ?? before?.value ?? kept(name, is),
  });
}

/** Everything booked and the commute, kept fresh, and what matters of it now. */
@Injectable({ providedIn: 'root' })
export class Itinerary {
  private readonly here = inject(Here);
  private readonly bookings = httpResource<Leg[]>(() => '/api/itinerary');
  private readonly commuting = httpResource<Commute | null>(() => '/api/commute');

  /** The reader's now, a minute at a time. */
  readonly now = signal(new Date());
  readonly reader = readerZone();

  private readonly booked = lasting('itinerary', this.bookings, isLegs);
  private readonly planned = lasting('commute', this.commuting, isCommute);

  private readonly legs = computed(() => this.booked()?.value ?? []);
  /** What is shown is from before: the server could not be asked. */
  private readonly unreached = computed(() => {
    const booked = this.booked();
    return !!booked && (!!this.bookings.error() || this.now().getTime() - booked.at.getTime() > FRESH_MS);
  });

  private readonly patient = signal(true);
  readonly loading = computed(
    () => (this.bookings.isLoading() && !this.booked()) || (this.patient() && this.commuting.status() === 'loading'),
  );
  readonly failed = computed(() => !!this.bookings.error() && !this.booked());
  /** When what is shown was loaded, when it could not be loaded now. */
  readonly offlineSince = computed(() => {
    const asking = this.bookings.isLoading() && !this.bookings.error();
    return this.unreached() && !asking ? (this.booked()?.at ?? null) : null;
  });

  readonly trips = computed(() => tripsOf(this.legs(), this.reader));
  /** Bookings that name no day. */
  readonly undated = computed(() => this.legs().filter((l) => !l.trip));

  /** The commute as last planned. With no signal the plan stands until its first
   *  train is in: under ground is where it is looked at. */
  private readonly commute = computed(() => {
    const plan = this.planned()?.value ?? null;
    const first = plan?.catches.at(0);
    const stands = this.commuting.hasValue() || (!!first && this.now() < new Date(first.arrives));
    return stands ? plan : null;
  });
  /** The device's own fix, offline only: online the server knows where the
   *  owner is, and a computer at home is not where they are. */
  readonly deviceFix = computed(() => (this.unreached() ? this.here.fix() : null));

  readonly moment = computed(() => momentOf(this.trips(), this.commute(), this.now(), this.reader, this.deviceFix()));

  constructor() {
    effect(() => {
      const n = next(this.legs(), this.now());
      const soon = !!n && n.at.getTime() - this.now().getTime() < WATCH_BEFORE_MS;
      if (soon && this.unreached()) this.here.start();
      else this.here.stop();
    });

    // The server looks trains up every two minutes near the time: while the
    // app is on screen it is asked as often, and at once on coming back.
    const doc = inject(DOCUMENT);
    let asked = Date.now();
    const tick = () => {
      this.now.set(new Date());
      if (doc.visibilityState !== 'visible' || Date.now() - asked < REFRESH_MS) return;
      asked = Date.now();
      this.reload();
    };
    const timer = setInterval(tick, 60_000);
    const patience = setTimeout(() => this.patient.set(false), PATIENCE_MS);
    doc.addEventListener('visibilitychange', tick);
    inject(DestroyRef).onDestroy(() => {
      clearInterval(timer);
      clearTimeout(patience);
      doc.removeEventListener('visibilitychange', tick);
    });
  }

  reload(): void {
    this.bookings.reload();
    this.commuting.reload();
  }
}
