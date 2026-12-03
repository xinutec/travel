import { DestroyRef, Injectable, inject, signal } from '@angular/core';

import { Fix } from './timeline';

/**
 * Where the phone is, while something wants to know. Never sent anywhere: the
 * page only compares it with a station. Without permission, without a fix, or
 * without geolocation at all, it stays `null` and nothing else changes.
 */
@Injectable({ providedIn: 'root' })
export class Here {
  readonly fix = signal<Fix | null>(null);
  private watch: number | null = null;

  constructor() {
    inject(DestroyRef).onDestroy(() => this.stop());
  }

  /** Starts watching, once; a refusal or an error only leaves it `null`. */
  start(): void {
    if (this.watch !== null || typeof navigator === 'undefined' || !('geolocation' in navigator)) return;
    this.watch = navigator.geolocation.watchPosition(
      (p) => this.fix.set({ lat: p.coords.latitude, lon: p.coords.longitude, accuracy: p.coords.accuracy }),
      () => this.fix.set(null),
      { enableHighAccuracy: true, maximumAge: 60_000, timeout: 30_000 },
    );
  }

  stop(): void {
    if (this.watch !== null) navigator.geolocation.clearWatch(this.watch);
    this.watch = null;
    this.fix.set(null);
  }
}
