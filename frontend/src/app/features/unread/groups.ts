import { Unread } from '../../models';

/** The messages one organisation sent, newest first. */
export interface SenderGroup {
  /** "booking.com" */
  key: string;
  messages: Unread[];
}

/** The address inside "Name <address>", or the whole string. */
function address(sender: string): string {
  const m = /<([^>]+)>/.exec(sender);
  return (m ? m[1] : sender).trim().toLowerCase();
}

/** The labels a country registers names under ("co.uk", "com.au"). */
const SECOND_LEVEL = new Set(['co', 'com', 'org', 'net', 'ac', 'gov', 'edu']);

/**
 * The organisation behind an address: its last two domain labels, or three
 * under a country's second level ("co.uk", "com.au"), so sg.booking.com and
 * property.booking.com are one sender and greateranglia.co.uk is not "co.uk".
 */
export function organisation(sender: string): string {
  const at = address(sender);
  const domain = at.includes('@') ? at.slice(at.lastIndexOf('@') + 1) : at;
  const labels = domain.split('.').filter((l) => l.length > 0);
  if (labels.length <= 2) return labels.join('.');
  const [second, last] = labels.slice(-2);
  const countrySecondLevel = last.length === 2 && SECOND_LEVEL.has(second);
  return labels.slice(countrySecondLevel ? -3 : -2).join('.');
}

/** Groups by organisation, the group with the newest message first. */
export function bySender(messages: Unread[]): SenderGroup[] {
  const groups = new Map<string, Unread[]>();
  for (const m of messages) {
    const key = organisation(m.sender) || m.sender;
    const list = groups.get(key);
    if (list) list.push(m);
    else groups.set(key, [m]);
  }
  const newest = (g: Unread[]) => Math.max(...g.map((m) => Date.parse(m.received_at)));
  return [...groups.entries()]
    .map(([key, list]) => ({
      key,
      messages: [...list].sort((a, b) => Date.parse(b.received_at) - Date.parse(a.received_at)),
    }))
    .sort((a, b) => newest(b.messages) - newest(a.messages));
}
