import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Observable } from 'rxjs';

import { Role, SavedPlace } from './models';

/** The writes; reads are `httpResource`s in the screens that show them. */
@Injectable({ providedIn: 'root' })
export class TravelApi {
  private readonly http = inject(HttpClient);

  /** Read new mail now. */
  syncNow(): Observable<void> {
    return this.http.post<void>('/api/gmail/sync', null);
  }

  /** Places to pick from: an address searched on the server. */
  places(q: string): Observable<SavedPlace[]> {
    return this.http.get<SavedPlace[]>('/api/places', { params: { q } });
  }

  setSaved(role: Role, place: SavedPlace): Observable<void> {
    return this.http.put<void>(`/api/saved/${role}`, place);
  }

  /** The place is where the phone is now (its OwnTracks position). */
  pin(role: Role): Observable<SavedPlace> {
    return this.http.put<SavedPlace>(`/api/pin/${role}`, null);
  }

  clearSaved(role: Role): Observable<void> {
    return this.http.delete<void>(`/api/saved/${role}`);
  }
}
