import { describe, expect, it } from 'vitest';

import { lineColour, rideColour } from './colour';
import { leg } from './testing/bookings';

describe('colours', () => {
  it('are a London line’s own, however it is written', () => {
    expect(lineColour('Metropolitan')).toBe('var(--line-metropolitan)');
    expect(lineColour('Metropolitan Line')).toBe('var(--line-metropolitan)');
    expect(lineColour('Hammersmith & City')).toBe('var(--line-hammersmith-city)');
    expect(lineColour('Bus 390')).toBe('var(--ride-local)');
  });

  it('are each railway’s, by its train’s name or who sold it', () => {
    const of = (name: string | null, provider: string | null = null) => rideColour(leg({ name, provider }));
    expect(of(null, 'Eurostar')).toBe('var(--ride-eurostar)');
    expect(of('TGV INOUI 9999')).toBe('var(--ride-sncf)');
    expect(of('ICE 999', 'DB AG')).toBe('var(--ride-central)');
    expect(of('1234')).toBe('var(--ride-other)');
    expect(rideColour(leg({ kind: 'flight', name: 'XX 1337' }))).toBe('var(--ride-flight)');
  });
});
