import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { Leg } from '../../models';
import { duration, strip } from '../../timeline';

/** Hours on the strip's scale are labelled every three. */
const TICK = 3;

/** Neighbouring legs take turns through these (`day-strip.scss`). */
const COLOURS = ['c0', 'c1', 'c2'] as const;

/**
 * One travel day as a bar: each leg a block, each change a dashed gap with
 * its length, on the reader's own clock.
 */
@Component({
  selector: 'app-day-strip',
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './day-strip.html',
  styleUrl: './day-strip.scss',
})
export class DayStrip {
  readonly legs = input.required<Leg[]>();

  readonly strip = computed(() => strip(this.legs()));
  readonly ticks = computed(() => {
    const s = this.strip();
    if (!s) return [];
    const out: number[] = [];
    for (let h = Math.ceil(s.start / TICK) * TICK; h < s.end; h += TICK) if (h > s.start) out.push(h);
    return out;
  });

  /** A position on the strip, as a percentage. */
  readonly at = (h: number) => {
    const s = this.strip()!;
    return ((h - s.start) / (s.end - s.start)) * 100;
  };
  readonly duration = duration;
  readonly colour = (i: number) => `seg ${COLOURS[i % COLOURS.length]}`;
  readonly hour = (h: number) => `${String(h % 24).padStart(2, '0')}:00`;
}
