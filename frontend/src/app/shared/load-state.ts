import { ChangeDetectionStrategy, Component, input, output } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { MatProgressBarModule } from '@angular/material/progress-bar';

/**
 * What a screen shows instead of its content: still loading, failed (with a
 * Retry), or loaded and empty. One at a time, in that order, so a failed load
 * is never shown as "nothing here".
 */
@Component({
  selector: 'app-load-state',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule, MatProgressBarModule],
  templateUrl: './load-state.html',
})
export class LoadState {
  readonly loading = input.required<boolean>();
  readonly failed = input.required<boolean>();
  readonly failedText = input.required<string>();
  readonly empty = input(false);
  readonly emptyText = input('');
  readonly retry = output();
}
