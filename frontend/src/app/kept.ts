// The last answer the app had, kept on the phone itself: the service worker's
// cache is one copy, this is the one the app owns, so a trip and its ticket
// open offline even when the worker has nothing (a first visit it did not yet
// control, a cache it dropped).

/** A kept value and when it was kept. */
export interface Kept<T> {
  value: T;
  at: Date;
}

const PREFIX = 'travel:kept:';

export function keep<T>(name: string, value: T, now = new Date()): void {
  try {
    localStorage.setItem(PREFIX + name, JSON.stringify({ at: now.toISOString(), value }));
  } catch {
    // Storage full or refused: the worker's copy is still there.
  }
}

/** What was kept under `name`, if `is` accepts it; anything unreadable or
 *  of another shape (an older app's) counts as nothing. */
export function kept<T>(name: string, is: (v: unknown) => v is T): Kept<T> | null {
  try {
    const raw = localStorage.getItem(PREFIX + name);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null || !('at' in parsed) || !('value' in parsed)) return null;
    const { at, value } = parsed;
    return typeof at === 'string' && is(value) ? { value, at: new Date(at) } : null;
  } catch {
    return null;
  }
}
