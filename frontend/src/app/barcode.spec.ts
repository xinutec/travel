import { describe, expect, it } from 'vitest';
import {
  BarcodeFormat,
  BinaryBitmap,
  DecodeHintType,
  HybridBinarizer,
  MultiFormatReader,
  RGBLuminanceSource,
  ResultMetadataType,
} from '@zxing/library';

import { render } from './barcode';
import type { Token, TokenFormat } from './models';

/**
 * The round trip: every token is drawn as the sheet draws it, the SVG is
 * rasterised, and a real decoder reads it back to the payload. A code that
 * renders but does not scan is the failure this guards. Every payload here
 * is invented, in the shape and size of the tickets found in the mail
 * (docs/design/tickets.md).
 */

/** Deterministic bytes, as base64: a binary ticket's payload. */
function bytes(n: number, seed: number): string {
  let x = seed;
  const out = Array.from({ length: n }, () => {
    x = (x * 1103515245 + 12345) & 0x7fffffff;
    return x >> 16;
  });
  return btoa(String.fromCharCode(...out.map((b) => b & 255)));
}

const t = (format: TokenFormat, payload: string, binary = false): Token => ({ format, payload, binary });

const TICKETS: [string, Token][] = [
  ['an ICE (binary Aztec, UIC 918.3 size)', t('aztec', bytes(330, 1), true)],
  ['a TGV (text Aztec)', t('aztec', 'i0CV' + '0123456789ABCDEFGHIJ'.repeat(9))],
  ['a Trainline Eurostar (PDF417)', t('pdf417', 'TESTEU ' + '1234567890 ABCDEF '.repeat(9))],
  [
    'a boarding pass (Aztec, IATA BCBP)',
    t('aztec', 'M1TRAVELLER/TEST      ETEST01 ZRHLHRLX 0318 345Y014C0140 147>5180  0345BLX              2A72412345678900 LX                        N'),
  ],
  ['a city ticket (binary QR)', t('qr', bytes(270, 2), true)],
  ['text QR with an accent', t('qr', 'Zürich HB → Bern, 2. Klasse')],
  ['binary PDF417', t('pdf417', bytes(120, 3), true)],
  ['Data Matrix', t('data_matrix', 'TEST-DATAMATRIX-0001')],
  ['Code 128', t('code128', 'TEST0001')],
  ['Code 39', t('code39', 'TEST-39')],
  ['EAN-13', t('ean13', '4006381333931')],
  ['ITF', t('itf', '12345678')],
];

const ZXING: Partial<Record<TokenFormat, BarcodeFormat>> = {
  qr: BarcodeFormat.QR_CODE,
  aztec: BarcodeFormat.AZTEC,
  pdf417: BarcodeFormat.PDF_417,
  data_matrix: BarcodeFormat.DATA_MATRIX,
  code128: BarcodeFormat.CODE_128,
  code39: BarcodeFormat.CODE_39,
  ean13: BarcodeFormat.EAN_13,
  itf: BarcodeFormat.ITF,
};

/**
 * bwip-js's SVG as pixels, `scale` to a module: its filled paths (even-odd
 * rings of straight edges, the 2D codes) and its stroked lines (the bars of
 * linear codes), black on white, sampled at pixel centres.
 */
function raster(svg: string, scale: number): { lum: Uint8ClampedArray; w: number; h: number } {
  const box = /viewBox="([^"]+)"/.exec(svg)?.[1].split(' ').map(Number) ?? [];
  const [w, h] = [box[2] * scale, box[3] * scale];
  const lum = new Uint8ClampedArray(w * h).fill(255);
  const ink = (x0: number, x1: number, y: number) => {
    for (let px = Math.max(0, Math.ceil(x0 * scale - 0.5)); px < Math.min(w, x1 * scale - 0.5); px++) {
      lum[y * w + px] = 0;
    }
  };
  for (const [, attrs] of svg.matchAll(/<path ([^>]*)\/>/g)) {
    const d = /\bd="([^"]+)"/.exec(attrs)?.[1] ?? '';
    const stroke = /stroke-width="([\d.]+)"/.exec(attrs);
    if (stroke) {
      const half = Number(stroke[1]) / 2;
      for (const m of d.matchAll(/M([\d.]+) ([\d.]+)L([\d.]+) ([\d.]+)/g)) {
        const [x, y0, , y1] = m.slice(1).map(Number);
        for (let py = 0; py < h; py++) {
          const y = (py + 0.5) / scale;
          if (y >= Math.min(y0, y1) && y < Math.max(y0, y1)) ink(x - half, x + half, py);
        }
      }
      continue;
    }
    const edges: [number, number, number, number][] = [];
    for (const ring of d.split('Z').filter((r) => r.trim())) {
      const pts = [...ring.matchAll(/[ML]([\d.]+) ([\d.]+)/g)].map((m) => [Number(m[1]), Number(m[2])]);
      pts.forEach((p, i) => edges.push([p[0], p[1], pts[(i + 1) % pts.length][0], pts[(i + 1) % pts.length][1]]));
    }
    for (let py = 0; py < h; py++) {
      const y = (py + 0.5) / scale;
      const xs = edges
        .filter(([, ay, , by]) => ay > y !== by > y)
        .map(([ax, ay, bx, by]) => ax + ((y - ay) * (bx - ax)) / (by - ay))
        .sort((a, b) => a - b);
      for (let k = 0; k + 1 < xs.length; k += 2) ink(xs[k], xs[k + 1], py);
    }
  }
  return { lum, w, h };
}

/** zxing hands binary back as text in windows-1252 (or as byte segments). */
const BYTE = new Map(
  Array.from({ length: 256 }, (_, b) => [new TextDecoder('windows-1252').decode(Uint8Array.of(b)), b]),
);

function scan(token: Token, svg: string): string {
  const { lum, w, h } = raster(svg, 3);
  const hints = new Map<DecodeHintType, unknown>([
    [DecodeHintType.POSSIBLE_FORMATS, [ZXING[token.format]]],
    [DecodeHintType.TRY_HARDER, true],
  ]);
  const result = new MultiFormatReader().decode(
    new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(lum, w, h))),
    hints,
  );
  if (!token.binary) return result.getText();
  const segments = result.getResultMetadata()?.get(ResultMetadataType.BYTE_SEGMENTS) as Uint8Array[] | undefined;
  const codes = segments
    ? segments.flatMap((s) => [...s].map((b) => b & 255))
    : [...result.getText()].map((c) => BYTE.get(c) ?? -1);
  return btoa(String.fromCharCode(...codes));
}

describe('barcode', () => {
  for (const [what, token] of TICKETS) {
    it(`draws ${what} so that a scanner reads the payload back`, () => {
      const svg = render(token);
      expect(svg).toContain('<svg');
      expect(scan(token, svg ?? '')).toBe(token.payload);
    });
  }

  it('draws Codabar', () => {
    // zxing's Codabar reader drops the start and stop letters, so this is
    // drawn but not round-tripped.
    expect(render(t('codabar', 'A1234B'))).toContain('<svg');
  });

  it('a link or an unknown token is no code', () => {
    expect(render(t('link', 'https://example.org/t'))).toBeNull();
    expect(render(t('unknown', 'maxicode:TEST'))).toBeNull();
  });

  it('refuses a payload the symbology cannot hold, rather than draw another', () => {
    expect(() => render(t('ean13', 'NOT DIGITS'))).toThrow();
  });
});
