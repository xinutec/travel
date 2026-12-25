import { ChangeDetectionStrategy, Component, computed, inject, input, signal } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { MatButtonModule } from '@angular/material/button';
import { MatIconModule } from '@angular/material/icon';

import { Row, clockChanges, details } from '../line';
import { legName } from '../names';
import { Tickets } from '../features/ticket/tickets';
import { WalkSketch } from './walk-sketch';

/** A day as one line downwards: each stop with its time, each booking opening
 *  to its details, its ticket beside it. */
@Component({
  selector: 'app-day-line',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [NgTemplateOutlet, MatButtonModule, MatIconModule, WalkSketch],
  templateUrl: './day-line.html',
  styleUrl: './day-line.scss',
})
export class DayLine {
  readonly rows = input.required<Row[]>();
  /** The reader's own zone, whose times go without saying. */
  readonly reader = input.required<string>();
  /** The day is under way: what is behind the reader steps back. */
  readonly underWay = input(true);

  readonly tickets = inject(Tickets);
  readonly legName = legName;

  readonly clocks = computed(() => clockChanges(this.rows(), this.reader()));
  readonly details = computed(
    () => new Map(this.rows().map((r) => [r.id, r.leg ? details(r.leg, this.reader()) : []])),
  );

  private readonly opened = signal<ReadonlySet<string>>(new Set());
  readonly isOpen = (row: Row) => this.opened().has(row.id);
  readonly opens = (row: Row) => !!row.walk || !!this.details().get(row.id)?.length;

  toggle(row: Row): void {
    this.opened.update((open) => {
      const next = new Set(open);
      if (!next.delete(row.id)) next.add(row.id);
      return next;
    });
  }
}
