#!/usr/bin/env bash
# Runs ON the droplet from ~/apps/itinerary. Usage: remote-deploy.sh <image-tag>
set -euo pipefail
cd "$(dirname "$0")"
tag="${1:?image tag required}"

if [ ! -f .env ]; then
  echo "POSTGRES_PASSWORD=$(openssl rand -hex 24)" > .env
  chmod 600 .env
fi
sed -i '/^IMAGE_TAG=/d' .env
echo "IMAGE_TAG=$tag" >> .env

docker network inspect monitoring >/dev/null 2>&1 || docker network create monitoring

docker compose pull
docker compose up -d --remove-orphans
docker image prune -f >/dev/null
docker compose ps
