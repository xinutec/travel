import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { MatCardModule } from '@angular/material/card';

import { Catch, Morning } from '../../models';

const CLOCK = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });

/**
 * A working morning, as the server last planned it while the owner was at
 * home: when to leave for which train, and when that is at work. Shown only
 * while the server keeps planning it; nothing here decides.
 */
@Component({
  selector: 'app-morning-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatCardModule],
  templateUrl: './morning-card.html',
  styleUrl: './morning-card.scss',
})
export class MorningCard {
  readonly morning = input.required<Morning>();
  readonly now = input.required<Date>();

  readonly first = computed(() => this.morning().catches.at(0) ?? null);
  readonly others = computed(() => this.morning().catches.slice(1));

  readonly clock = (iso: string) => CLOCK.format(new Date(iso));

  /** "Leave now", or "Leave by 08:10". */
  readonly leave = (c: Catch): string =>
    new Date(c.leave_by) <= this.now() ? 'Leave now' : `Leave by ${this.clock(c.leave_by)}`;

  /** "12 min most days, 14 at most · your walks". */
  readonly walk = computed(() => {
    const w = this.morning().walk;
    const most = Math.round(w.median_min);
    const atMost = Math.round(w.p80_min);
    const span = most === atMost ? `${most} min` : `${most} min most days, ${atMost} at most`;
    const from = w.source === 'health' ? `your last ${w.n} walks` : 'TfL’s estimate';
    return `Walk to ${this.morning().station}: ${span} · ${from}`;
  });
}
