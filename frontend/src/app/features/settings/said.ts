import { HttpErrorResponse } from '@angular/common/http';

/** The server's own sentence for a refusal, else a fallback. */
export function said(e: unknown, fallback: string): string {
  if (e instanceof HttpErrorResponse) {
    const body: unknown = e.error;
    if (typeof body === 'object' && body !== null && 'error' in body) {
      const text: unknown = body.error;
      if (typeof text === 'string') return text;
    }
  }
  return fallback;
}
