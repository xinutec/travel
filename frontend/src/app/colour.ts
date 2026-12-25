import { Leg } from './models';

/** The London lines styles.scss has a colour for, by TfL's names. */
const LINES = new Set([
  'bakerloo',
  'central',
  'circle',
  'district',
  'dlr',
  'elizabeth',
  'hammersmith-city',
  'jubilee',
  'liberty',
  'lioness',
  'metropolitan',
  'mildmay',
  'northern',
  'piccadilly',
  'suffragette',
  'victoria',
  'waterloo-city',
  'weaver',
  'windrush',
]);

/** The colour of a line of a city's transport, as a token of styles.scss. */
export function lineColour(line: string): string {
  const id = line
    .toLowerCase()
    .replace(/ line$/, '')
    .replace(' & ', '-');
  return LINES.has(id) ? `var(--line-${id})` : 'var(--ride-local)';
}

/** Whose train it is, by what its number starts with or who sold it. */
const RIDES: [RegExp, string][] = [
  [/eurostar|thalys/i, 'var(--ride-eurostar)'],
  [/tgv|inoui|ouigo|sncf|intercit[ée]s|\bter\b/i, 'var(--ride-sncf)'],
  [/\b(ice|ic|ec|re|rb|irc|ir)\b|\bdb\b|deutsche bahn|sbb/i, 'var(--ride-central)'],
];

/** The colour a booked ride is drawn in: one for each railway, so a line and
 *  its ticket are known at a glance. */
export function rideColour(leg: Leg): string {
  if (leg.kind === 'flight') return 'var(--ride-flight)';
  const says = `${leg.name ?? ''} ${leg.provider ?? ''}`;
  return RIDES.find(([is]) => is.test(says))?.[1] ?? 'var(--ride-other)';
}
