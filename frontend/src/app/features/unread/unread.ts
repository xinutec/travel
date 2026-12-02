import { ChangeDetectionStrategy, Component } from '@angular/core';
import { httpResource } from '@angular/common/http';
import { MatButtonModule } from '@angular/material/button';
import { MatIconModule } from '@angular/material/icon';
import { MatProgressBarModule } from '@angular/material/progress-bar';

import { Unread as UnreadMessage } from '../../models';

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
  imports: [MatButtonModule, MatIconModule, MatProgressBarModule],
  templateUrl: './unread.html',
  styleUrl: './unread.scss',
})
export class Unread {
  readonly messages = httpResource<UnreadMessage[]>(() => '/api/unread', { defaultValue: [] });

  readonly received = (iso: string) => RECEIVED.format(new Date(iso));
  /** The message in Gmail's web app. */
  readonly gmail = (id: string) => `https://mail.google.com/mail/u/0/#all/${encodeURIComponent(id)}`;
}
