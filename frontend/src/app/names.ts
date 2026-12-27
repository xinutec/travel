import { Leg, Place } from './models';

const KIND: Record<Leg['kind'], string> = {
  train: 'Train',
  bus: 'Bus',
  flight: 'Flight',
  lodging: 'Stay',
  event: 'Event',
  ticket: 'Ticket',
  other: 'Booking',
};

/** "Eurostar 9014"; "Train 1234" for a number alone, "Eurostar" for none. */
export function legName(leg: Leg): string {
  if (!leg.name) return leg.provider ?? KIND[leg.kind];
  return /^\d+$/.test(leg.name) ? `${KIND[leg.kind]} ${leg.name}` : leg.name;
}

/** A place as it is said: "London St Pancras", without the ticket's "Int’l". */
export function placeName(place: Place | null | undefined): string {
  return place?.name.replace(/ Int['’]l$/, '') ?? '';
}

/** What shuts before a ride leaves: a station's gates, or a flight's own. */
export function gatesClose(leg: Leg): string {
  return leg.kind === 'flight' ? 'Gate closes' : 'Gates close';
}

/** Names a leg across refreshes. */
export function legId(leg: Leg): string {
  return [leg.kind, leg.reference, leg.name, leg.starts.utc ?? leg.starts.local].join('|');
}
