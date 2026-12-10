#!/usr/bin/env bash
# Pulihkan database dari hasil scripts/backup.sh
# Pakai: ./scripts/restore.sh /srv/backup/nusatrack/db-20261210-030000.sql.gz
set -euo pipefail

BERKAS="${1:?pakai: $0 <berkas-db-*.sql.gz>}"
cd "$(dirname "$0")/.."
COMPOSE="${COMPOSE:-docker compose --env-file .env.production -f docker-compose.prod.yml}"

echo "PERHATIAN: semua data di database saat ini akan ditimpa."
read -r -p "Ketik 'ya' untuk lanjut: " jawab
[ "$jawab" = "ya" ] || { echo "dibatalkan"; exit 1; }

gunzip -c "$BERKAS" | $COMPOSE exec -T db sh -c 'psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"'
echo "restore selesai. Cek: curl -fsS https://\$DOMAIN/health"
