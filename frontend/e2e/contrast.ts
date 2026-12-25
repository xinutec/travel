import { expect, type Page } from '@playwright/test';

/** Text a reader must make out, and marks they must only see (WCAG 1.4.3, 1.4.11). */
const TEXT = 4.5;
const MARK = 3;

/** Runs in the page: what stands out too little from what it is drawn on, and
 *  by how much. Text against the nearest painted background; the line's colour
 *  tokens against the paper. */
function faint([text, mark]: [number, number]): string[] {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 1;
  const pen = canvas.getContext('2d', { willReadFrequently: true })!;
  // The canvas reads any colour the page can compute.
  const pixel = (colour: string): number[] => {
    pen.clearRect(0, 0, 1, 1);
    pen.fillStyle = colour;
    pen.fillRect(0, 0, 1, 1);
    return [...pen.getImageData(0, 0, 1, 1).data];
  };
  const light = (colour: string): number => {
    const [r, g, b] = pixel(colour).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const ratio = (a: string, b: string): number => {
    const [dark, bright] = [light(a), light(b)].sort((x, y) => x - y);
    return (bright + 0.05) / (dark + 0.05);
  };
  const behind = (e: Element | null): string => {
    for (let at = e; at; at = at.parentElement) {
      const colour = getComputedStyle(at).backgroundColor;
      if (pixel(colour)[3] === 255) return colour;
    }
    return getComputedStyle(document.body).backgroundColor;
  };

  const poor: string[] = [];
  for (const e of document.querySelectorAll('body *')) {
    const words = [...e.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE && n.textContent?.trim());
    if (!words.length || !e.checkVisibility()) continue;
    const least = e.matches('mat-icon') ? mark : text;
    const got = ratio(getComputedStyle(e).color, behind(e));
    if (got < least) poor.push(`"${e.textContent?.trim().slice(0, 40)}" ${got.toFixed(2)}`);
  }

  const probe = document.body.appendChild(document.createElement('i'));
  const paper = getComputedStyle(document.body).backgroundColor;
  const tokens = [...document.styleSheets]
    .flatMap((s) => [...s.cssRules])
    .flatMap((r) => (r instanceof CSSStyleRule ? [...r.style] : []))
    .filter((name) => /^--(line|ride)-/.test(name));
  for (const name of new Set(tokens)) {
    probe.style.color = `var(${name})`;
    const got = ratio(getComputedStyle(probe).color, paper);
    if (got < mark) poor.push(`${name} ${got.toFixed(2)}`);
  }
  probe.remove();
  return tokens.length ? poor : ['no colour tokens found: the check measures nothing'];
}

/** Runs in the page: done once no colour is fading. Material fades a label's
 *  when the scheme changes, and halfway it is neither scheme's; one fade's end
 *  can start another, in what inherits from it. */
async function settled(): Promise<void> {
  for (;;) {
    const fades = document.getAnimations().filter((a) => a.effect?.getComputedTiming().endTime !== Infinity);
    if (!fades.length) return;
    await Promise.allSettled(fades.map((a) => a.finished));
  }
}

/** Everything on the page is readable, in the light and in the dark. */
export async function expectReadable(page: Page): Promise<void> {
  for (const colorScheme of ['dark', 'light'] as const) {
    await page.emulateMedia({ colorScheme });
    await page.evaluate(settled);
    expect(await page.evaluate(faint, [TEXT, MARK] as [number, number]), colorScheme).toEqual([]);
  }
}
