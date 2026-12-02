#!/bin/sh
set -eu
# Stands in for kitinerary-extractor in the DB tests: the real one is Linux
# only. A message mentioning TICKETS yields the fixture; anything else, nothing.
case "$1" in
--version) echo "stub-extractor ${STUB_VERSION:-1}"; exit 0 ;;
esac
if grep -q TICKETS; then
  cat "$(dirname "$0")/two_documents_one_ice.json"
else
  echo "[]"
fi
