# travel (Android)

travel.xinutec.org as an app on the phone: a single full-screen **WebView** in the
fleet's shared shell (`org.xinutec:shell`, `~/Code/ui-harness/android`), with a
home-screen icon and no browser chrome. It renders as Chrome does, since the
system WebView is Chromium.

The site is **private** — its DNS points inside the WireGuard tunnel — and
**behind a Nextcloud sign-in**. The WebView keeps the session cookie, so it is a
one-time login; the app needs only `INTERNET`, as the VPN is set up by the OS. A
phone off the VPN cannot resolve the host at all.

## What it does

Nothing but the address and the login hop; everything else is the shell's.

- Loads `https://travel.xinutec.org/` — hardcoded (`MainActivity.TRAVEL_URL`).
- `allowedHosts` names the app **and `dash.xinutec.org`**: without the identity
  provider on that list, the OAuth round-trip is ejected to the browser and the
  app can never sign in. Every other link opens in the real browser.
- The shell handles insets, bars painted from the page's surface colour, Back
  through the SPA history, and reopening on the last in-app page.
- Light or dark follows the phone: a WebView tells its page
  `prefers-color-scheme` by whether the app's theme is a light one, so the theme
  is light in `values` and dark in `values-night`.

Runs on any Android 8+ (minSdk 26) device.

## The icon

A suitcase on travel's red (`#C62828`), the one launcher colour no other fleet
app uses. The launcher icon is the source: `frontend/public/icon.svg` is
generated from it (`nix run ../dev-lint#dev-lint -- --icons .`).

## Install

The Pixel's install plan builds and installs it when its version is behind:
`plan-run android-pixel11 --settings plan/settings.json --apply` in xinutec-infra.
