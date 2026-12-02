# travel

Travel on the Xinutec fleet. First, every reservation in one place: trains,
flights, hotels, events, appointments.
Reads them from Gmail, extracts them with KDE's kitinerary, keeps the tickets
offline on the phone, and writes each leg to the calendar.

Design: [`docs/design/overview.md`](docs/design/overview.md). Nothing is built yet.

## Link Gmail

`scripts/google-auth.py CLIENT_JSON OUT` runs Google's loopback consent for
`gmail.readonly` and writes the refresh token to `OUT` (mode 600). The OAuth
client is "Xinutec Travel" in the same Google Cloud project as health's, which
is published to Production so the token does not expire after 7 days. Neither
the client secret nor the token goes in this repository.
