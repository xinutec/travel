// A ticket's barcode drawn as SVG on the phone, so it shows with no signal.
// The only file that knows bwip-js (docs/design/tickets.md, slice 1).
import {
  azteccode,
  code128,
  code39,
  datamatrix,
  drawingSVG,
  ean13,
  interleaved2of5,
  pdf417,
  qrcode,
  rationalizedCodabar,
  type RenderOptions,
} from 'bwip-js/browser';

import type { Token, TokenFormat } from './models';

type Encoder = (opts: RenderOptions, drawing: ReturnType<typeof drawingSVG>) => string;

/** The bwip-js encoder for each format kitinerary names; a link and an
 *  unknown prefix are no code at all. */
const ENCODERS: Record<TokenFormat, [string, Encoder] | null> = {
  qr: ['qrcode', qrcode],
  aztec: ['azteccode', azteccode],
  code128: ['code128', code128],
  data_matrix: ['datamatrix', datamatrix],
  pdf417: ['pdf417', pdf417],
  code39: ['code39', code39],
  ean13: ['ean13', ean13],
  itf: ['interleaved2of5', interleaved2of5],
  codabar: ['rationalizedCodabar', rationalizedCodabar],
  link: null,
  unknown: null,
};

/** The payload as bwip-js takes it: a binary one as one character per byte. */
function text(token: Token): string {
  return token.binary ? atob(token.payload) : token.payload;
}

/**
 * The code as an SVG document (black on white, its quiet zone kept, sized by
 * its viewBox), or null for what is no code. Throws when the payload does not
 * fit the symbology: a wrong code must not look like a ticket.
 */
export function render(token: Token): string | null {
  const encoder = ENCODERS[token.format];
  if (!encoder) return null;
  const [bcid, encode] = encoder;
  const linear = ['code128', 'code39', 'ean13', 'itf', 'codabar'].includes(token.format);
  return encode(
    {
      bcid,
      text: text(token),
      // Bytes are bytes: bwip-js would otherwise write the text as UTF-8.
      binarytext: token.binary,
      scale: 1,
      // The quiet zone scanners need: 4 modules round a 2D code, 10 beside a bar code.
      paddingwidth: linear ? 10 : 4,
      paddingheight: linear ? 0 : 4,
      backgroundcolor: 'FFFFFF',
      barcolor: '000000',
      ...(linear ? { height: 15 } : {}),
    },
    drawingSVG(),
  );
}
