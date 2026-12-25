import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { Answer } from '../moment';

/** The one thing to know, large enough to read while walking. */
@Component({
  selector: 'app-big-answer',
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './big-answer.html',
  styleUrl: './big-answer.scss',
})
export class BigAnswer {
  readonly answer = input.required<Answer>();
  /** A clock time is drawn larger than words, which need the width. */
  readonly isClock = computed(() => /^\d/.test(this.answer().value) && this.answer().value.includes(':'));
}
