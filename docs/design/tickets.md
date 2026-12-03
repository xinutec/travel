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

**Research first, recorded in this file before code** (it decides server side
vs phone, roadmap phase 3's two mechanisms):

1. The owner signs in to eurostar.com in the ChromeDebug profile once
   (their credentials, typed by them).
2. Record the dashboard's network traffic over CDP
   (`~/Code/xinutec-infra/mac-mini/browser/cdp.py`; add a `net` capture if it
   lacks one) while opening a booking and its tickets: the booking lookup
   (the emails' links open it by `pnr` and surname), the ticket download, and
   what each needs — cookie session, bearer token, or `pnr` + surname alone.
3. Note whether a bot wall answers a plain server request (as Asda's
   Cloudflare does), and what the ticket is: PDF, Wallet pass, or a barcode
   string in JSON.

**Then, by what step 3 found:**
- *Server side* (preferred, if `pnr` + surname or a stored session works from
  a plain request): `src/providers/eurostar.rs` fetches, for each Eurostar leg
  ahead without a ticket, the ticket document.
- *On the phone* (if it needs a browser): the Android app runs the dashboard
  in a hidden WebView (life's `ShopBridge`, `~/Code/life/android/.../ShopBridge.kt`)
  and posts the document to the server.

**Either way, the document goes the same way as an email's:**
- A new table `document` (owner, provider, reference, content type, bytes,
  fetched at, extracted, extractor version), kept verbatim like
  `source_message`.
- kitinerary reads it (its Eurostar script reads Eurostar's PDF and Wallet
  pass barcodes), and the token joins the leg through the same merge: same
  reference and day. Slice 1 then shows it, with nothing new on the screen.
- Refetch only what lacks a ticket, at most daily, and never more often than
  a person would click: it is someone else's site.

**Done when:** a Eurostar booked directly shows its QR in the app, read from a
ticket the app fetched itself.

## Slice 3 — the rest of the ticket path

- The ticket offline for certain, not only by the service worker's cache:
  check `frontend/e2e/offline-boot.spec.ts` in life and copy its guard.
- The PDF itself, for an inspector who wants paper: stored documents (slice 2)
  and email attachments served at `/api/documents/{id}`, opened from the sheet.

## How a new provider joins later (SNCF Connect, DB, airlines)

The same two steps as Eurostar: find where its ticket lives and what fetching
it needs; then a `providers/<name>.rs` (server) or a bridge op (phone) that
produces a `document`. Everything after the document is shared. Booking
(phase 3) reuses the provider's session and code: a provider that can fetch a
ticket is most of the way to booking one.
