import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { Track } from '../track';

/** A way from here to there as one line: dotted on foot, coloured on a ride,
 *  and filled as far as you are. */
@Component({
  selector: 'app-way-track',
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './way-track.html',
  styleUrl: './way-track.scss',
})
export class WayTrack {
  readonly track = input.required<Track>();
  /** Each stretch as wide as it is long, with room for its label's words. */
  readonly columns = computed(() =>
    this.track()
      .stretches.map((s) => `minmax(min-content, ${s.minutes}fr)`)
      .join(' '),
  );
}
