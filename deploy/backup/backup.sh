#!/usr/bin/env bash
# Runs ON the droplet, nightly, from itinerary-backup.timer. Dumps the production database to
# /var/backups/itinerary and keeps 30 days. See "Backups" in the README for restoring.
set -euo pipefail
umask 077
cd /root/apps/itinerary

dir=/var/backups/itinerary
keep_days=30
mkdir -p "$dir"
chmod 700 "$dir"

final="$dir/itinerary-$(date -u +%Y%m%dT%H%M%SZ).dump"
tmp="$final.partial"
trap 'rm -f "$tmp"' EXIT

docker compose exec -T db pg_dump -U app -d app --format=custom > "$tmp"
# Read the dump back before trusting it. A truncated file fails here.
docker compose exec -T db pg_restore --file=/dev/null < "$tmp"
mv "$tmp" "$final"

# Only reached after a good backup, so failures never eat into the old ones.
find "$dir" -maxdepth 1 -name 'itinerary-*.dump' -mtime "+$keep_days" -delete
echo "saved $final ($(stat -c %s "$final") bytes)"
