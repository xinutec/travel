import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';
import { MatIconModule } from '@angular/material/icon';

import { placeName } from '../../names';
import { Connection, duration } from '../../timeline';

/** Fewer minutes over than this, and the change takes a brisk walk. */
const TIGHT_MIN = 5;

/** Whether you will make the next train, in words. */
@Component({
  selector: 'app-change-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatCardModule, MatIconModule],
  templateUrl: './change-card.html',
  styleUrl: './change-card.scss',
})
export class ChangeCard {
  readonly change = input.required<Connection>();

  readonly says = computed(() => {
    const { spare, walk, routed, onward } = this.change();
    const foot = walk ? ` after walking ${routed ? '' : 'about '}${duration(walk)} to ${placeName(onward.from)}` : '';
    if (spare < 0) {
      return {
        tone: 'act',
        icon: 'warning',
        answer: 'You may miss your next train',
        why: `${duration(-spare)} short${foot}`,
      };
    }
    return spare < TIGHT_MIN
      ? { tone: 'soft', icon: 'directions_walk', answer: 'Walk straight to your next train', why: `${duration(spare)} to spare${foot}` }
      : { tone: 'ok', icon: 'check_circle', answer: 'You’ll make your next train', why: `${duration(spare)} to spare${foot}` };
  });
}
