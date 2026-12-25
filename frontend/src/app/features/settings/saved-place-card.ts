import { ChangeDetectionStrategy, Component, computed, inject, input, signal } from '@angular/core';
import { httpResource } from '@angular/common/http';
import { Observable } from 'rxjs';
import { MatButtonModule } from '@angular/material/button';
import { MatCardModule } from '@angular/material/card';
import { MatFormFieldModule } from '@angular/material/form-field';
import { MatInputModule } from '@angular/material/input';

import { LoadState } from '../../shared/load-state';
import { Role, SavedPlace } from '../../models';
import { TravelApi } from '../../travel-api';
import { said } from './said';

/** What the card says, by place. */
interface Text {
  title: string;
  failed: string;
  /** Under the place, once set: what it is used for. */
  set: string;
  /** Before one is set. */
  unset: string;
  /** Beside "Set to where I am now". */
  here: string;
}

const TEXT: Record<Role, Text> = {
  home: {
    title: 'Home',
    failed: 'Could not load home.',
    set: "After a journey's last train, the way home is planned to here.",
    unset: "Set home, and after a journey's last train the way home is planned.",
    here: 'At home? Set it to where your phone is now, to the metre.',
  },
  work: {
    title: 'Work',
    failed: 'Could not load work.',
    set: 'On working days the way there and back is planned.',
    unset: 'Set work, and on working days the way there and back is planned.',
    here: 'At work? Set it to where your phone is now, to the metre.',
  },
};

/** One of the owner's places: searched, pinned where the phone is, renamed or cleared. */
@Component({
  selector: 'app-saved-place-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [MatButtonModule, MatCardModule, MatFormFieldModule, MatInputModule, LoadState],
  templateUrl: './saved-place-card.html',
  styleUrl: './saved-place-card.scss',
})
export class SavedPlaceCard {
  private readonly api = inject(TravelApi);

  /** Which place; not `role`, which the host would carry as an ARIA role. */
  readonly which = input.required<Role>();
  readonly text = computed(() => TEXT[this.which()]);
  readonly place = httpResource<SavedPlace | null>(() => `/api/saved/${this.which()}`);
  /** Picking a place: shown when none is set, or on "Change". */
  readonly picking = signal(false);
  /** Editing the name, the place kept. */
  readonly renaming = signal(false);
  readonly found = signal<SavedPlace[] | null>(null);
  readonly busy = signal(false);
  readonly problem = signal<string | null>(null);

  /** Runs one write; on success `done`, then the place is read again. */
  private write<T>(call: Observable<T>, failed: string, done: () => void = () => undefined): void {
    this.busy.set(true);
    this.problem.set(null);
    call.subscribe({
      next: () => {
        done();
        this.busy.set(false);
        this.place.reload();
      },
      error: (e: unknown) => {
        this.problem.set(said(e, failed));
        this.busy.set(false);
      },
    });
  }

  private picked = () => {
    this.picking.set(false);
    this.found.set(null);
  };

  /** Looks an address up on the server, for picking. */
  search(q: string): void {
    if (q.trim().length < 3) return;
    this.busy.set(true);
    this.problem.set(null);
    this.api.places(q.trim()).subscribe({
      next: (places) => {
        this.found.set(places);
        this.busy.set(false);
      },
      error: (e: unknown) => {
        this.problem.set(said(e, 'Could not search for that address.'));
        this.busy.set(false);
      },
    });
  }

  pick(place: SavedPlace): void {
    const name = this.text().title.toLowerCase();
    this.write(this.api.setSaved(this.which(), place), `Could not set ${name}.`, this.picked);
  }

  /** Gives the place another name, its position kept ("59 Example Road"). */
  rename(place: SavedPlace, label: string): void {
    if (!label.trim()) return;
    const name = this.text().title.toLowerCase();
    this.write(
      this.api.setSaved(this.which(), { ...place, label: label.trim() }),
      `Could not rename ${name}.`,
      () => this.renaming.set(false),
    );
  }

  /** The place is where the phone is now: exact, where an address search is not. */
  pinHere(): void {
    const name = this.text().title.toLowerCase();
    this.write(this.api.pin(this.which()), `Could not set ${name} here.`, this.picked);
  }

  clear(): void {
    const name = this.text().title.toLowerCase();
    this.write(this.api.clearSaved(this.which()), `Could not clear ${name}.`);
  }
}
