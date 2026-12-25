import { ChangeDetectionStrategy, Component, DestroyRef, inject, signal } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { catchError, forkJoin, map, of } from 'rxjs';
import { MatButtonModule } from '@angular/material/button';
import { MAT_DIALOG_DATA, MatDialogModule } from '@angular/material/dialog';
import { MatIconModule } from '@angular/material/icon';

import { brightness } from '../../bridge';
import type { Leg, Pdf } from '../../models';
import { legName } from '../../names';
import { forLeg, pdfUrl, type LegPdf } from '../../pdfs';
import { TicketCode } from './ticket-code';

/**
 * A booking's tickets full screen, one per page, the code large on white, at
 * full brightness in the Android app.
 */
@Component({
  selector: 'app-ticket-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule, MatDialogModule, MatIconModule, TicketCode],
  templateUrl: './ticket-sheet.html',
  styleUrl: './ticket-sheet.scss',
})
export class TicketSheet {
  readonly leg = inject<Leg>(MAT_DIALOG_DATA);
  readonly name = legName(this.leg);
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
}
