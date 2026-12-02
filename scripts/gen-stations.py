#!/usr/bin/env python3
"""Regenerate src/data/benerail.tsv: Benerail station code -> English name.

kitinerary resolves a Benerail code (Eurostar's tickets use them) to a place
but keeps the code as its name, so a leg reads "GBSPX -> FRPNO". The names come
from Wikidata, property P8448 (Benerail station ID) -- the same property
kitinerary's own station table is generated from.

    scripts/gen-stations.py
"""

import json
import os
import urllib.parse
import urllib.request

QUERY = """SELECT ?code ?label WHERE {
  ?s wdt:P8448 ?code .
  ?s rdfs:label ?label FILTER(lang(?label) = "en")
}"""
OUT = os.path.join(os.path.dirname(__file__), "..", "src", "data", "benerail.tsv")


def short(label: str) -> str:
    """'St Pancras railway station' -> 'St Pancras'."""
    for suffix in (" railway station", " train station", " station"):
        if label.endswith(suffix):
            return label[: -len(suffix)]
    return label


def main() -> None:
    url = "https://query.wikidata.org/sparql?" + urllib.parse.urlencode({"query": QUERY})
    req = urllib.request.Request(
        url,
        headers={
            "Accept": "application/sparql-results+json",
            "User-Agent": "travel-station-table/1.0 (personal app)",
        },
    )
    with urllib.request.urlopen(req, timeout=120) as resp:
        rows = json.load(resp)["results"]["bindings"]
    names: dict[str, set[str]] = {}
    for r in rows:
        code = r["code"]["value"].strip().upper()
        if len(code) == 5 and code.isalnum():
            names.setdefault(code, set()).add(short(r["label"]["value"].strip()))
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("# Benerail code<TAB>name, from Wikidata P8448. Regenerate: scripts/gen-stations.py\n")
        for code in sorted(names):
            # Several items can share a code; the shortest name is the station.
            f.write(f"{code}\t{min(names[code], key=lambda n: (len(n), n))}\n")
    print(f"{len(names)} codes -> {OUT}")


if __name__ == "__main__":
    main()
