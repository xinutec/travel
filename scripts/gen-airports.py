#!/usr/bin/env python3
"""Regenerate src/data/airports.tsv: IATA code -> the airport's name, town,
country and coordinates.

A boarding pass names its airports by code ("VIE -> LIS"). The rest comes from
OurAirports (public domain): every large airport with a schedule, and Europe's
medium ones.

    scripts/gen-airports.py
"""

import csv
import io
import os
import unicodedata
import urllib.request

URL = "https://davidmegginson.github.io/ourairports-data/airports.csv"
OUT = os.path.join(os.path.dirname(__file__), "..", "src", "data", "airports.tsv")


def short(name: str) -> str:
    """'London Heathrow Airport' -> 'London Heathrow'."""
    for suffix in (" International Airport", " Airport", " airport"):
        if name.endswith(suffix):
            return name[: -len(suffix)]
    return name


def plain(s: str) -> str:
    """Without accents or case: 'Zürich' -> 'zurich'."""
    marks = unicodedata.normalize("NFKD", s)
    return "".join(c for c in marks if not unicodedata.combining(c)).casefold()


def town(municipality: str, name: str) -> str:
    """'Paris (Orly, Val-de-Marne)' -> 'Paris'; of several, the one the airport
    is named after: 'Ingliston, Edinburgh' -> 'Edinburgh'; and in the airport's
    spelling: 'Zurich' -> 'Zürich'."""
    parts = [p.strip() for p in municipality.split("(")[0].replace("/", ",").split(",")]
    named = [p for p in parts if p and p in name]
    found = (named or [p for p in parts if p] or [short(name)])[0]
    return short(name) if plain(found) == plain(short(name)) else found


def main() -> None:
    with urllib.request.urlopen(URL, timeout=60) as resp:
        text = resp.read().decode("utf-8")
    rows = {}
    for r in csv.DictReader(io.StringIO(text)):
        code = r["iata_code"].strip()
        wanted = r["type"] == "large_airport" or (
            r["type"] == "medium_airport" and r["continent"] == "EU"
        )
        if len(code) == 3 and wanted and r["scheduled_service"] == "yes":
            rows[code] = (
                short(r["name"].strip()),
                town(r["municipality"], r["name"]),
                r["iso_country"],
                f"{float(r['latitude_deg']):.4f}",
                f"{float(r['longitude_deg']):.4f}",
            )
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(
            "# IATA code<TAB>name<TAB>town<TAB>country<TAB>latitude<TAB>longitude, from"
            " OurAirports (public domain). Regenerate: scripts/gen-airports.py\n"
        )
        for code in sorted(rows):
            f.write("\t".join((code, *rows[code])) + "\n")
    print(f"{len(rows)} airports -> {OUT}")


if __name__ == "__main__":
    main()
