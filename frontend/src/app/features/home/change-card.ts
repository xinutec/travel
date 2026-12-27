import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';
import { MatIconModule } from '@angular/material/icon';

import { Leg } from '../../models';
import { placeName } from '../../names';
import { duration } from '../../timeline';
import { clockIn } from '../../when';

/** Fewer minutes over than this, and the change takes a brisk walk. */
const TIGHT_MIN = 5;

/** The minutes behind the answer: "1 h 40 to spare after walking 11 min to
 *  Paris Est", "5 min too late for RER D at 15:29 to Paris Gare de Lyon". */
function why({ change, walk, leave, from, starts }: Leg, reader: string): string {
  const left = change?.spare ?? 0;
  const minutes = duration(Math.abs(left));
  const to = ` to ${placeName(from)}`;
  if (!walk && leave) {
    const at = clockIn(leave.ride?.at ?? leave.at, starts.zone ?? reader);
    return `${minutes} ${left < 0 ? 'too late for' : 'to spare before'} ${leave.ride?.line ?? 'the walk'} at ${at}${to}`;
  }
  return `${minutes} ${left < 0 ? 'short' : 'to spare'}${walk ? ` after walking ${duration(walk.minutes)}${to}` : ''}`;
}

/** Whether you will make the next train, in words. */
@Component({
  selector: 'app-change-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatCardModule, MatIconModule],
  templateUrl: './change-card.html',
  styleUrl: './change-card.scss',
})
export class ChangeCard {
  /** The ride changed to. */
  readonly onward = input.required<Leg>();
  readonly reader = input.required<string>();

  readonly says = computed(() => {
    const { spare, missed } = this.onward().change ?? { spare: 0, missed: false };
    if (missed) return { tone: 'act', icon: 'warning', answer: 'You’ll probably miss your next train' };
    if (spare < 0) return { tone: 'act', icon: 'warning', answer: 'You may miss your next train' };
    return spare < TIGHT_MIN
      ? { tone: 'soft', icon: 'directions_walk', answer: 'Walk straight to your next train' }
      : { tone: 'ok', icon: 'check_circle', answer: 'You’ll make your next train' };
  });
  readonly why = computed(() => why(this.onward(), this.reader()));
}
