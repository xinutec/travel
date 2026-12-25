import { ChangeDetectionStrategy, Component, input } from '@angular/core';

import { Stroke } from '../trips';

/** A trip as one small line: its rides in their colours, dotted where they
 *  change, a ring where it stays. */
@Component({
  selector: 'app-trip-strokes',
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './trip-strokes.html',
  styleUrl: './trip-strokes.scss',
})
export class TripStrokes {
  readonly line = input.required<Stroke[]>();
}
