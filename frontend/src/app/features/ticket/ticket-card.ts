import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { MatCardModule } from '@angular/material/card';

import { Leg } from '../../models';
import { TicketCode } from './ticket-code';
import { Tickets } from './tickets';

/** One thing the ticket is asked for: "Coach" "4". */
interface Fact {
  label: string;
  value: string;
}

/** "Coach 4, seat 32" as its parts; what is not written so, as it is. */
function seat(leg: Leg): Fact[] {
  if (!leg.seat) return [];
  const parts = /^Coach (\S+?)(?:, seat (\S+))?$/i.exec(leg.seat);
  if (!parts) return [{ label: 'Seat', value: leg.seat.replace(/^Seat /, '') }];
  const [, coach, place] = parts;
  return [{ label: 'Coach', value: coach }, ...(place ? [{ label: 'Seat', value: place }] : [])];
}

/** The ticket itself, on the screen while it is needed: at the station, at the
 *  door. A tap makes it as large and bright as the phone can. */
@Component({
  selector: 'app-ticket-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule, MatCardModule, TicketCode],
  templateUrl: './ticket-card.html',
  styleUrl: './ticket-card.scss',
})
export class TicketCard {
  readonly leg = input.required<Leg>();
  readonly tickets = inject(Tickets);

  readonly facts = computed((): Fact[] => {
    const leg = this.leg();
    const number = /\d+$/.exec(leg.name ?? '')?.[0];
    const train = leg.kind === 'train' && number ? [{ label: 'Train', value: number }] : [];
    // With no code to show, the booking is what is asked for instead.
    const booking = !leg.tickets.length && leg.reference ? [{ label: 'Booking', value: leg.reference }] : [];
    return [...seat(leg), ...(booking.length ? booking : train)];
  });
}
