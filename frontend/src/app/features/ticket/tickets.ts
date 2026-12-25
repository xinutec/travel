import { Injectable, inject } from '@angular/core';
import { Dialogs } from '@xinutec/ui-scaffold';

import { Leg } from '../../models';
import { TicketSheet } from './ticket-sheet';

/** Opens a booking's tickets full screen; back closes them. */
@Injectable({ providedIn: 'root' })
export class Tickets {
  private readonly dialogs = inject(Dialogs);

  open(leg: Leg): void {
    this.dialogs.open(TicketSheet, {
      data: leg,
      width: '100vw',
      maxWidth: '100vw',
      height: '100dvh',
      panelClass: 'ticket-sheet',
      autoFocus: false,
    });
  }
}
