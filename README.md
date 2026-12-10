# NusaTrack — Sistem Penomoran Surat PT Mahakam Indonusa

Sistem internal untuk menerbitkan dan mengarsipkan nomor surat. Bukan produk untuk klien eksternal.

Stack: **Rust penuh** — axum 0.8, sqlx 0.8, PostgreSQL 16, Tailwind 4 (standalone CLI), HTMX. PDF surat dirender lewat sidecar headless Chromium.

## Prasyarat
- Rust ≥ 1.80
- Docker (untuk PostgreSQL saat dev)
- `bin/tailwindcss` (diunduh, tidak masuk repo)

## Jalan pertama kali
```bash
cp .env.example .env                # sesuaikan DATABASE_URL
docker compose up -d                # PostgreSQL 16 di 127.0.0.1:5432
cargo run                           # migrasi otomatis jalan saat start
curl localhost:8080/health          # {"status":"ok","db":"up",...}
```

## Tailwind
```bash
curl -sL -o bin/tailwindcss \
  https://github.com/tailwindlabs/tailwindcss/releases/latest/download/tailwindcss-linux-x64
chmod +x bin/tailwindcss
./bin/tailwindcss -i static/input.css -o static/app.css --minify
./bin/tailwindcss -i static/input.css -o static/app.css --watch   # saat ngoding
```

## Struktur
```
src/
  main.rs        bootstrap + router + graceful shutdown
  config.rs      env → Config
  db.rs          pool + sqlx::migrate!() embedded
  error.rs       AppError → 500 JSON
  routes/        handler per fitur
migrations/      SQL, dijalankan otomatis saat start
static/          input.css → app.css (hasil build, di-commit)
templates/       template HTML (MiniJinja)
```


## Deploy produksi (VPS)

```bash
git clone https://github.com/Bhayu-Satriaa/NusaTrack.git /srv/nusatrack
cd /srv/nusatrack
cp .env.production.example .env.production     # isi DOMAIN, POSTGRES_PASSWORD
docker compose --env-file .env.production -f docker-compose.prod.yml up -d --build
curl -fsS https://<domain>/health
```

Yang berjalan: `app` (axum + Chromium untuk PDF), `db` (PostgreSQL 16), `caddy` (HTTPS otomatis).
Volume persisten: `pgdata`, `uploads`, `caddy_data`.

Wajib di produksi: `COOKIE_SECURE=true` (sudah default di Dockerfile) dan `BASE_URL` = URL HTTPS,
karena Chromium memuat gambar kop lewat URL itu.

### Backup
```bash
chmod +x scripts/*.sh
./scripts/backup.sh                                  # db + uploads ke /srv/backup/nusatrack
crontab -e    # 5 3 * * * /srv/nusatrack/scripts/backup.sh >> /var/log/nusatrack-backup.log 2>&1
./scripts/restore.sh /srv/backup/nusatrack/db-XXXXXXXX-XXXXXX.sql.gz
```
Rotasi otomatis 14 hari. Uji restore ke DB kosong secara berkala — jangan tunggu kejadian nyata.

## Operasional
```bash
nusatrack set-password admin@mahakamindonusa.co.id   # password dibaca dari stdin
```
Akun admin pertama dibuat otomatis saat tabel `users` kosong.

## Alur pemakaian
1. **Ambil Nomor** — pilih jenis + mitra + tanggal, nomor langsung terbit.
2. **Detail surat** — cetak PDF berkop, unggah lampiran (PDF/JPG/PNG/DOCX, maks 10 MB).
3. **Batalkan** — nomor bebas dipakai lagi sesuai setelan `reuse_policy`
   (`draft_only` = hanya saat masih draft, `always` = selalu).
4. **Impor** — CSV dari Google Sheet, pratinjau per baris dulu, baru commit.
5. **Log** — semua aksi tulis tercatat: siapa, kapan, IP.

## Format nomor
Dua pola, dipilih per jenis surat lewat kolom `letter_categories.pattern`:

| Jenis | Contoh | Pattern |
|---|---|---|
| SJ, SPH, INV | `INV/MI/003/X/2026` | `{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}` |
| SPP | `SPP-01/PT. MNK-MI/VIII/2024` | `{KODE}-{SEQ}/{KODE_MITRA}-{KODE_PT}/{ROM}/{YYYY}` |

Urutan nomor dihitung per (jenis surat, mitra, tahun). Reset setiap tahun.
Nomor batal bisa dipakai ulang sesuai setting `reuse_policy` (`draft_only` / `always`).

## Migrasi database
File di `migrations/` dijalankan sekali, urut nama. Jangan edit file yang sudah pernah dipakai — buat file baru.