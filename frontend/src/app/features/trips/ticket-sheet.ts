import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  inject,
  signal,
} from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { catchError, forkJoin, map, of } from 'rxjs';
import { DomSanitizer, type SafeUrl } from '@angular/platform-browser';
import { MatButtonModule } from '@angular/material/button';
import { MAT_DIALOG_DATA, MatDialogModule } from '@angular/material/dialog';
import { MatIconModule } from '@angular/material/icon';

import { render } from '../../barcode';
import { brightness } from '../../bridge';
import type { Leg, Pdf, Token } from '../../models';
import { forLeg, pdfUrl, type LegPdf } from '../../pdfs';

/** One ticket as the sheet shows it. */
interface Page {
  token: Token;
  /** The drawn code as an image URL; null for a link or a token that is no code. */
  image: SafeUrl | null;
  /** Why the code could not be drawn. */
  error: string | null;
}

/** The SVG as an image, its edges kept sharp when scaled. */
function dataUrl(svg: string): string {
  const crisp = svg.replace('<svg ', '<svg shape-rendering="crispEdges" ');
  return 'data:image/svg+xml;base64,' + btoa(crisp);
}

/**
 * A leg's tickets full screen, one per page, the code large on white, at full
 * brightness in the Android app. Drawn on the phone from the cached
 * itinerary, so it opens with no signal.
 */
@Component({
  selector: 'app-ticket-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule, MatDialogModule, MatIconModule],
  templateUrl: './ticket-sheet.html',
  styleUrl: './ticket-sheet.scss',
})
export class TicketSheet {
  readonly leg = inject<Leg>(MAT_DIALOG_DATA);
  private readonly sanitizer = inject(DomSanitizer);
  readonly pages: Page[] = this.leg.tickets.map((token) => this.page(token));
  /** The ticket as a PDF, for an inspector who wants paper; none offline
   *  unless opened before. */
  readonly pdfs = signal<LegPdf[]>([]);
  /** Asking for the PDFs failed (offline, most likely): said, not hidden. */
  readonly pdfsFailed = signal(false);
  readonly pdfUrl = pdfUrl;

  constructor() {
    const http = inject(HttpClient);
    if (this.leg.messages.length) {
      forkJoin(
        this.leg.messages.map((message) =>
          http.get<Pdf[]>(`/api/messages/${message}/pdfs`).pipe(
            map((list) => ({ ok: true, pdfs: list.map((p) => ({ ...p, message })) })),
            catchError(() => of({ ok: false, pdfs: [] as LegPdf[] })),
          ),
        ),
      ).subscribe((answers) => {
        this.pdfs.set(forLeg(this.leg, answers.flatMap((a) => a.pdfs)));
        this.pdfsFailed.set(answers.every((a) => !a.ok));
      });
    }
    brightness(true);
    inject(DestroyRef).onDestroy(() => brightness(false));
  }

  private page(token: Token): Page {
    try {
      const svg = render(token);
      // A data URL of bwip-js's own markup, which holds only shapes. Angular's
      // URL check passes no SVG, so it is vouched for here.
      const image = svg && this.sanitizer.bypassSecurityTrustUrl(dataUrl(svg));
      return { token, image, error: null };
    } catch (e) {
      // bwip-js says which character or length the symbology refused.
      return { token, image: null, error: e instanceof Error ? e.message : 'the library refused it' };
    }
  }
}
