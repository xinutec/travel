import { ChangeDetectionStrategy, Component, computed, input, signal } from '@angular/core';
import { MatIconModule } from '@angular/material/icon';

import { lineColour } from '../../colour';
import { Catch, Commute, Trouble } from '../../models';
import { LONDON } from '../../track';
import { clockIn } from '../../when';

/** What one line's trouble means for the way: nothing, or something. */
interface Notice {
  line: string;
  says: string;
  tone: 'ok' | 'soft' | 'act';
  icon: string;
  /** TfL's own words, one tap away. */
  reason: string | null;
}

function notice({ line, status, reason, serious, yours }: Trouble): Notice {
  const same = { line, reason };
  if (!yours) {
    return { ...same, says: `${line}: ${status.toLowerCase()}, but not on your stretch`, tone: 'ok', icon: 'check_circle' };
  }
  const says = `${line}: ${status.toLowerCase()}`;
  return serious ? { ...same, says, tone: 'act', icon: 'warning' } : { ...same, says, tone: 'soft', icon: 'schedule' };
}

/** Under the commute's first train: the ones after it, and how the lines run. */
@Component({
  selector: 'app-commute-more',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatIconModule],
  templateUrl: './commute-more.html',
  styleUrl: './commute-more.scss',
})
export class CommuteMore {
  readonly commute = input.required<Commute>();

  readonly start = computed(() => this.commute().phase === 'start');
  readonly others = computed(() => (this.commute().phase === 'aboard' ? [] : this.commute().catches.slice(1)));
  readonly there = computed(() => (this.commute().bound === 'work' ? 'at work' : 'home'));
  /** The first train's time is TfL's timetable: the live board did not say. */
  readonly timetabled = computed(() => this.commute().phase !== 'aboard' && this.commute().catches.at(0)?.live === false);

  /** Trouble first, then what only sounds like it; `null` when TfL is silent. */
  readonly notices = computed(() => {
    const order = ['act', 'soft', 'ok'];
    return this.commute().troubles?.map(notice).sort((a, b) => order.indexOf(a.tone) - order.indexOf(b.tone)) ?? null;
  });
  readonly opened = signal<string | null>(null);

  readonly colour = lineColour;
  readonly clock = (iso: string) => clockIn(iso, LONDON);
  /** What to act on: leaving by, else the train itself. */
  readonly when = (c: Catch) => this.clock(this.start() ? c.leave_by : c.departs);
  readonly train = (c: Catch) => (this.start() ? `${c.line} ${this.clock(c.departs)}` : c.line);
}
