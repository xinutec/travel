import { ChangeDetectionStrategy, Component, computed } from '@angular/core';
import { httpResource } from '@angular/common/http';
import { MatExpansionModule } from '@angular/material/expansion';
import { scaffoldTitle } from '@xinutec/ui-scaffold';

import { Unread as UnreadMessage } from '../../models';
import { LoadState } from '../../shared/load-state';
import { bySender } from './groups';

const RECEIVED = new Intl.DateTimeFormat('en-GB', {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
});

/**
 * The booking mail nothing was found in. Many are rightly empty (a survey, a
 * delay notice); the ones that are not are where an extractor is missing, and
 * a silent miss is what this list exists to prevent.
 */
@Component({
  selector: 'app-unread',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatExpansionModule, LoadState],
  templateUrl: './unread.html',
  styleUrl: './unread.scss',
})
export class Unread {
  readonly messages = httpResource<UnreadMessage[]>(() => '/api/unread', { defaultValue: [] });
  readonly groups = computed(() => bySender(this.messages.value()));

  readonly received = (iso: string) => RECEIVED.format(new Date(iso));
  /** The message in Gmail's web app. */
  readonly gmail = (id: string) => `https://mail.google.com/mail/u/0/#all/${encodeURIComponent(id)}`;

  constructor() {
    scaffoldTitle(() => 'Not understood');
  }
}
