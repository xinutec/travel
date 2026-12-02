import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Observable } from 'rxjs';

/** The writes; reads are `httpResource`s in the screens that show them. */
@Injectable({ providedIn: 'root' })
export class TravelApi {
  private readonly http = inject(HttpClient);

  /** Read new mail now. */
  syncNow(): Observable<void> {
    return this.http.post<void>('/api/gmail/sync', null);
  }
}
