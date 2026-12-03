# travel — tickets in the app

The roadmap's phase 1 starts here ([`../roadmap.md`](../roadmap.md)): the
ticket itself, shown at the gate, so the operators' apps can go. Each slice
below is end to end: from where the ticket lives to a code a scanner reads.

## What there is to work with

Measured 2026-12-03 on the live data: kitinerary already pulls the barcode
payload out of PDF tickets and passes, into `reservedTicket.ticketToken`
(or `ticketToken` on a bare `Ticket`), as `<format>:<payload>`.

| Ticket | Token format | Where it came from |
|---|---|---|
| A TGV INOUI | `aztecCode` (text) | Trainline's PDF |
| An ICE | `aztecbin` (base64 of binary) | Trainline's PDF |
| A Eurostar booked on Trainline | `pdf417` | Trainline's PDF |
| SWISS boarding passes | `aztecCode` (IATA BCBP) | SWISS's email |
| An Air Canada flight | `aztecCode` | Air Canada's email |
| A Zurich (ZVV) single ticket | `qrcodebin` | SBB's email |

kitinerary's token prefixes, from its `src/lib/datatypes/token.cpp` (26.08.3),
matched case-insensitively and followed by `:` (text) or `bin:` (base64, only
where the symbology takes binary): `qrCode` (binary too), `aztecCode` (text
only), `aztec` (binary only, so it appears as `aztecbin:`, "for historic
reasons"), `barcode128`, `datamatrix`, `pdf417` (binary too), `code39`,
`ean13`, `itf`, `codabar`; and `http…` is a link, not a code. So `qrcodebin`
is QR binary and `aztecbin` is Aztec binary. The parser mirrors this table,
longest prefix first (`aztecCode` before `aztec`), and keeps any other prefix
as unknown with its text, never dropped.

Eurostar booked directly is the one that is not there: its emails carry no
ticket. The ticket (a PDF and Wallet passes, with a static QR, not an app-only
rotating code) is issued in Eurostar's customer dashboard after the API step.

## Slice 1 — show the barcodes already read (TGV, ICE, Trainline's Eurostar)

End to end with no new source: render what kitinerary found.

**Backend.**
- `itinerary::Leg` gains `tickets: Vec<Token>`, merged across copies of a leg
  (deduplicated by payload). `Token { format: TokenFormat, payload: String,
  binary: bool }` (payload still base64 when binary), parsed in a new
  `src/token.rs` by the table above.
- `Ticket` legs (a bare ticket, e.g. ZVV) carry their own token the same way.
- Test: the fixture tokens of every format above parse; an unknown prefix is
  kept; merge keeps one copy of a token seen twice.

**Frontend.**
- Rendering with `bwip-js` (MIT, pure JS, Aztec, QR, PDF417, DataMatrix,
  Code 128; binary payloads through its byte input). Import only the symbologies
  used (`bwip-js/browser` named exports); check the bundle growth stays small.
  Rendered on the phone, so it works offline from the cached itinerary.
- A leg card with a ticket gets a ticket button; it opens a full-screen sheet:
  the code large on white, quiet zone kept, the leg's name, seat and reference
  under it. Several tickets on one leg page sideways.
- `src/app/barcode.ts`: `render(token) -> SVG/canvas`, one function, the only
  place that knows the library.
- **The test that matters is a round trip**: render each fixture token, decode
  the image with a reader (`@zxing/library` in the unit test), compare the
  decoded bytes with the payload. A code that renders but does not scan is the
  failure this guards. Plus a layout test of the sheet at phone width.

**Android.**
- Full brightness while the sheet is open: a `TravelBridge` web-message
  listener in `MainActivity` (the pattern of life's bridges: origin-checked,
  main frame only) with `brightness(on: Boolean)` setting
  `window.attributes.screenBrightness` to 1 or back to the system's. The page
  calls it when the sheet opens and closes; in a browser it is absent and
  nothing happens.

**Done when:** on the phone, an ICE ticket opens as a full-screen code that a
barcode-scanner app reads back as the payload, with the phone offline.

## Slice 2 — Eurostar's own tickets

**What was found** (the research, 2026-12): Eurostar's site talks to one
GraphQL gateway (`site-api.eurostar.com/gateway`) that answers a booking and
its ticket PDFs for a reference and surname, but refuses a plain request
(403) and only answers a browser. Opening the dashboard's "Get your tickets"
page emails the tickets: never load it unattended.

That email ("Your Eurostar tickets to …") holds no ticket, but links to the
ticket's Wallet pass on `tickets-api.eurostar.com`, which a plain request
fetches. kitinerary reads the pass: the reservation, the train number, the
seat and the barcode.

**So the path is the mail's:** `documents.rs` follows the Wallet links in
Eurostar's ticket emails, once each (a failure again at most daily), keeps
the pass verbatim in `document`, and kitinerary reads it like a message. The
itinerary merges what it yields by reference and day, and slice 1 shows the
code. No browser and no login. The ticket email comes when Eurostar issues the
ticket; the hidden WebView stays the fallback for an operator whose ticket is
only in its dashboard.

## Slice 3 — the rest of the ticket path

The ticket offline for certain (life's offline-boot guard), and the PDF itself
on demand for an inspector who wants paper.

## How a new provider joins

Find where its ticket lives and what fetching it needs; then a server-side
provider or a phone bridge op that produces a `document`. Everything after the
document is shared, and a provider that can fetch a ticket is most of the way
to booking one (phase 3).

## Open work

In the task system: `task list`, subjects starting `travel:` (the Eurostar
research, the `document` table, the fetch, offline, the PDF, more providers).
