import { Injectable, inject } from '@angular/core';
import { SwUpdate, VersionReadyEvent } from '@angular/service-worker';
import {
  type PagePort,
  type ServiceWorkerPort,
  SwUpdates,
} from '@xinutec/ui-harness/sw-updates';
import { filter } from 'rxjs';

/** Session-scoped, so it survives the very reload it guards. */
const RECOVERY_KEY = 'travel.sw-recovery-attempted';

/**
 * Self-update, so an app left open does not go on running an old build.
 *
 * ⚠ **ngsw alone caches an app that never learns a new build exists**: the shell
 * and the last answers are cached for offline use, and nothing checks for a newer
 * build.
 *
 * The rules live in `@xinutec/ui-harness/sw-updates`, and the one that matters most
 * is the re-check on becoming visible: ngsw only re-checks at a navigation, which a
 * resumed long-lived tab — a phone app's WebView — never performs.
 *
 * This class is only the adapter. The policy is shared and unit-tested against a fake;
 * what is here is the Angular wiring, which is the part a test cannot reach.
 */
@Injectable({ providedIn: 'root' })
export class AppSwUpdates {
  private readonly sw = inject(SwUpdate);

  private readonly serviceWorker: ServiceWorkerPort = ((sw: SwUpdate) => ({
    // Bound to a local, not `this`: an object-literal getter does not capture the
    // enclosing `this` lexically, and a copied boolean would freeze `isEnabled` at
    // construction when start() must read the live value.
    get isEnabled(): boolean {
      return sw.isEnabled;
    },
    onVersionReady: (handler: () => void): void => {
      sw.versionUpdates
        .pipe(filter((event): event is VersionReadyEvent => event.type === 'VERSION_READY'))
        .subscribe(() => handler());
    },
    onUnrecoverable: (handler: () => void): void => {
      // The cached build is broken and the server no longer holds the files to
      // repair it — what a roll-forward deploy of :latest leaves a client whose
      // cache was evicted meanwhile. Only a fresh load escapes.
      sw.unrecoverable.subscribe(() => handler());
    },
    checkForUpdate: () => sw.checkForUpdate(),
    activateUpdate: () => sw.activateUpdate(),
  }))(this.sw);

  private readonly page: PagePort = {
    get hidden(): boolean {
      return document.visibilityState === 'hidden';
    },
    onVisibilityChange: (handler: () => void): void => {
      document.addEventListener('visibilitychange', handler);
    },
    recoveryAttempted: () => sessionStorage.getItem(RECOVERY_KEY) !== null,
    markRecoveryAttempted: () => sessionStorage.setItem(RECOVERY_KEY, '1'),
    reload: () => document.location.reload(),
    now: () => Date.now(),
  };

  private readonly policy = new SwUpdates(this.serviceWorker, this.page);

  start(): void {
    this.policy.start();
  }
}
