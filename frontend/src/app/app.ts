import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { Scaffold } from '@xinutec/ui-scaffold';

import { AppSwUpdates } from './sw-updates';
import { Telemetry } from './telemetry';

@Component({
  selector: 'app-root',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RouterOutlet, Scaffold],
  templateUrl: './app.html',
  styleUrl: './app.scss',
})
export class App {
  /**
   * The client activity trace. Started here and referred to nowhere else: it
   * subscribes to the router and taps clicks globally, so no screen has to
   * remember to join — and a trace each screen must opt into is one with holes
   * in exactly the screens nobody thought about.
   */
  private readonly telemetry = inject(Telemetry);

  /**
   * Self-update. Started here for the same reason the trace is: an app that has
   * to be told to check for a new build shows a stale one on whichever screen
   * nobody thought about.
   */
  private readonly swUpdates = inject(AppSwUpdates);

  constructor() {
    // After the field initialisers, so the router this subscribes to exists.
    // Idempotent, so a shell recreated in a test does not stack listeners.
    this.telemetry.init();
    this.swUpdates.start();
  }
}
