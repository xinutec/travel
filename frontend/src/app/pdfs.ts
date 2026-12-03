import type { Leg, Pdf } from './models';

/** A PDF of one of a leg's messages. */
export interface LegPdf extends Pdf {
  message: number;
}

/** Where a PDF is served. */
export function pdfUrl(p: LegPdf): string {
  return `/api/messages/${p.message}/pdfs/${p.index}`;
}

/**
 * The PDFs that are this leg's tickets: one email can carry a whole trip's
 * (Trainline names each by its booking), so those naming the leg's reference
 * when any do, else all of them; one copy of each name.
 */
export function forLeg(leg: Leg, all: LegPdf[]): LegPdf[] {
  const ref = leg.reference;
  const named = ref ? all.filter((p) => p.name?.includes(ref)) : [];
  const chosen = named.length ? named : all;
  const seen = new Set<string>();
  return chosen.filter((p) => {
    const key = p.name ?? `${p.message}/${p.index}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}
