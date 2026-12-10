#!/usr/bin/env bash
# Backup harian: dump PostgreSQL + arsip lampiran. Rotasi 14 hari.
# Pasang di cron:  5 3 * * * /srv/nusatrack/scripts/backup.sh >> /var/log/nusatrack-backup.log 2>&1
set -euo pipefail

cd "$(dirname "$0")/.."                       # root project
COMPOSE="${COMPOSE:-docker compose --env-file .env.production -f docker-compose.prod.yml}"
TUJUAN="${BACKUP_DIR:-/srv/backup/nusatrack}"
SIMPAN_HARI="${SIMPAN_HARI:-14}"
cap() { date +%Y%m%d-%H%M%S; }

mkdir -p "$TUJUAN"

# 1. database
$COMPOSE exec -T db sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --clean --if-exists' \
    | gzip > "$TUJUAN/db-$(cap).sql.gz"

# 2. lampiran
$COMPOSE exec -T app tar -C /data -cf - uploads \
    | gzip > "$TUJUAN/uploads-$(cap).tar.gz"

# 3. rotasi
find "$TUJUAN" -name 'db-*.sql.gz' -mtime +"$SIMPAN_HARI" -delete
find "$TUJUAN" -name 'uploads-*.tar.gz' -mtime +"$SIMPAN_HARI" -delete

echo "backup selesai: $(ls -1t "$TUJUAN" | head -2 | tr '\n' ' ')"
