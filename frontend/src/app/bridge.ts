// The Android app's one native bridge (android/.../MainActivity.kt). Absent in
// a browser, where each call does nothing.

interface BridgeWindow extends Window {
  TravelBridge?: { postMessage?: (message: string) => void };
}

/** Full brightness while a ticket's code is on screen, so a scanner reads it. */
export function brightness(on: boolean): void {
  (window as BridgeWindow).TravelBridge?.postMessage?.(JSON.stringify({ op: 'brightness', on }));
}
