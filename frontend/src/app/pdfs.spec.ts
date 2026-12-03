import { describe, expect, it } from 'vitest';

import type { Leg } from './models';
import { forLeg, pdfUrl, type LegPdf } from './pdfs';

const pdf = (message: number, index: number, name: string | null): LegPdf => ({ message, index, name, bytes: 1 });
const leg = (reference: string | null) => ({ reference }) as Pick<Leg, 'reference'> as Leg;

describe('a leg’s PDFs', () => {
  // One booking email with the whole trip's tickets, each named by its booking.
  const trip = [pdf(7, 0, 'TESTAA_Testville_Ticket1.pdf'), pdf(7, 1, '000000000001_Paris_Ticket1.pdf')];

  it('are the ones naming its booking', () => {
    expect(forLeg(leg('000000000001'), trip)).toEqual([trip[1]]);
  });

  it('are all of them when none names it, once per name', () => {
    const again = [...trip, pdf(9, 0, 'TESTAA_Testville_Ticket1.pdf')];
    expect(forLeg(leg('OTHER1'), again)).toEqual(trip);
    expect(forLeg(leg(null), [pdf(1, 0, null)])).toHaveLength(1);
  });

  it('are served from their message', () => {
    expect(pdfUrl(trip[1])).toBe('/api/messages/7/pdfs/1');
  });
});
