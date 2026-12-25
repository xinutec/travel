import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { DomSanitizer, type SafeUrl } from '@angular/platform-browser';

import { render } from '../../barcode';
import type { Token } from '../../models';

/** The code as drawn: its image, or why there is none. */
interface Drawn {
  image: SafeUrl | null;
  error: string | null;
}

/** The SVG as an image, its edges kept sharp when scaled. */
function dataUrl(svg: string): string {
  const crisp = svg.replace('<svg ', '<svg shape-rendering="crispEdges" ');
  return 'data:image/svg+xml;base64,' + btoa(crisp);
}

/** One ticket's code, drawn on the phone from the kept itinerary, so it shows
 *  with no signal. */
@Component({
  selector: 'app-ticket-code',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule],
  templateUrl: './ticket-code.html',
  styleUrl: './ticket-code.scss',
})
export class TicketCode {
  private readonly sanitizer = inject(DomSanitizer);
  readonly token = input.required<Token>();
  /** Which of a booking's codes this is, for a screen reader. */
  readonly label = input('Ticket code');

  readonly drawn = computed((): Drawn => {
    try {
      const svg = render(this.token());
      // A data URL of bwip-js's own markup, which holds only shapes. Angular's
      // URL check passes no SVG, so it is vouched for here.
      return { image: svg && this.sanitizer.bypassSecurityTrustUrl(dataUrl(svg)), error: null };
    } catch (e) {
      // bwip-js says which character or length the symbology refused.
      return { image: null, error: e instanceof Error ? e.message : 'the library refused it' };
    }
  });
}
