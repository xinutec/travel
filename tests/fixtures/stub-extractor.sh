#!/bin/sh
set -eu
# Stands in for kitinerary-extractor in the DB tests: the real one is Linux
# only. A message mentioning TICKETS yields the fixture, one mentioning REVIEW
# only an EmailMessage (as Booking.com's review requests do), anything else [].
case "$1" in
--version) echo "stub-extractor ${STUB_VERSION:-1}"; exit 0 ;;
esac
input=$(cat)
case "$input" in
*TICKETS*) cat "$(dirname "$0")/two_documents_one_ice.json" ;;
*REVIEW*) echo '[{"@type": "EmailMessage", "description": "Review your stay"}]' ;;
*) echo "[]" ;;
esac
