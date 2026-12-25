import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { Walk } from '../models';
import { Fix, duration } from '../timeline';

/** Drawing units; the SVG scales to the card's width. */
const WIDTH = 300;
const HEIGHT = 140;
const PAD = 12;

/**
 * The walk between two stations as a line, no map: where it starts, where it
 * ends, and where the phone is when it knows. Drawn from data kept with the
 * itinerary, so it works offline.
 */
@Component({
  selector: 'app-walk-sketch',
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './walk-sketch.html',
  styleUrl: './walk-sketch.scss',
})
export class WalkSketch {
  readonly walk = input.required<Walk>();
  /** Where the phone is, when it knows; drawn only on the sketch's area. */
  readonly fix = input<Fix | null>(null);
  /** "11 min on foot from Paris Est, 734 m by Rue d'Alsace, with stairs". */
  readonly says = computed(() => {
    const { from, minutes, metres, via, stairs } = this.walk();
    const by = via.length ? ` by ${via.slice(0, 2).join(' and ')}` : '';
    return `${duration(minutes)} on foot from ${from}, ${metres} m${by}${stairs ? ', with stairs' : ''}`;
  });
  readonly width = WIDTH;
  readonly height = HEIGHT;

  readonly drawn = computed(() => {
    const line = this.walk().line;
    if (line.length < 2) return null;
    // Flat projection: near enough over a walk; longitude narrowed by latitude.
    const lat0 = line[0][0];
    const k = Math.cos((lat0 * Math.PI) / 180);
    const xs = line.map(([, lon]) => lon * k);
    const ys = line.map(([lat]) => -lat);
    const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
    const scale = Math.min((WIDTH - 2 * PAD) / (x1 - x0 || 1), (HEIGHT - 2 * PAD) / (y1 - y0 || 1));
    const ox = (WIDTH - (x1 - x0) * scale) / 2;
    const oy = (HEIGHT - (y1 - y0) * scale) / 2;
    const at = (lat: number, lon: number): [number, number] => [
      ox + (lon * k - x0) * scale,
      oy + (-lat - y0) * scale,
    ];
    const pts = line.map(([lat, lon]) => at(lat, lon));
    const f = this.fix();
    const you = f ? at(f.lat, f.lon) : null;
    const inside = you && you[0] >= 0 && you[0] <= WIDTH && you[1] >= 0 && you[1] <= HEIGHT;
    return {
      points: pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' '),
      start: pts[0],
      goal: pts[pts.length - 1],
      you: inside ? you : null,
    };
  });
}
