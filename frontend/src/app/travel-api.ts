import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Observable } from 'rxjs';

import { Home } from './models';

/** The writes; reads are `httpResource`s in the screens that show them. */
@Injectable({ providedIn: 'root' })
export class TravelApi {
  private readonly http = inject(HttpClient);

  /** Read new mail now. */
  syncNow(): Observable<void> {
    return this.http.post<void>('/api/gmail/sync', null);
  }

  /** Places to pick a home from: an address searched on the server. */
  places(q: string): Observable<Home[]> {
    return this.http.get<Home[]>('/api/places', { params: { q } });
  }

  setHome(home: Home): Observable<void> {
    return this.http.put<void>('/api/home', home);
  }

  /** Home where the phone is now (its OwnTracks position). */
  homeHere(): Observable<Home> {
    return this.http.put<Home>('/api/pin-home', null);
  }

  clearHome(): Observable<void> {
    return this.http.delete<void>('/api/home');
  }
}
