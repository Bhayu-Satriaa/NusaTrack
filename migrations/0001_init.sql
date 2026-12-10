-- Fase 1: skema inti sistem penomoran surat PT Mahakam Indonusa
-- Idempoten: aman dijalankan sekali lewat sqlx::migrate!

CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TYPE letter_status AS ENUM ('draft', 'terkirim', 'batal');

CREATE TABLE users (
    id            BIGSERIAL PRIMARY KEY,
    email         TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    nama          TEXT NOT NULL,
    aktif         BOOLEAN NOT NULL DEFAULT TRUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- tower-sessions-sqlx-store memakai skemanya sendiri; tabel ini hanya untuk rate limit login
CREATE TABLE login_attempts (
    id         BIGSERIAL PRIMARY KEY,
    email      TEXT NOT NULL,
    ip         INET,
    sukses     BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX login_attempts_email_time ON login_attempts (email, created_at DESC);

CREATE TABLE partners (
    id     BIGSERIAL PRIMARY KEY,
    kode   TEXT NOT NULL UNIQUE,
    nama   TEXT NOT NULL,
    aktif  BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE TABLE letter_categories (
    id          BIGSERIAL PRIMARY KEY,
    kode        TEXT NOT NULL UNIQUE,
    nama        TEXT NOT NULL,
    -- token: {KODE} {KODE_PT} {KODE_MITRA} {SEQ} {ROM} {MM} {YYYY}
    pattern     TEXT NOT NULL,
    seq_pad     SMALLINT NOT NULL DEFAULT 3 CHECK (seq_pad BETWEEN 1 AND 6),
    per_partner BOOLEAN NOT NULL DEFAULT FALSE,
    aktif       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE letters (
    id            BIGSERIAL PRIMARY KEY,
    nomor         TEXT NOT NULL UNIQUE,
    category_id   BIGINT NOT NULL REFERENCES letter_categories(id),
    partner_id    BIGINT REFERENCES partners(id),
    ref_no        TEXT,                       -- nomor eksternal mitra, mis. 083/MDG-MKM/IX/2024
    tanggal_surat DATE NOT NULL,
    tujuan        TEXT NOT NULL,
    keterangan    TEXT,
    status        letter_status NOT NULL DEFAULT 'draft',
    arsip_url     TEXT,
    created_by    BIGINT NOT NULL REFERENCES users(id),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX letters_tanggal   ON letters (tanggal_surat DESC);
CREATE INDEX letters_category  ON letters (category_id, tanggal_surat DESC);
CREATE INDEX letters_status    ON letters (status) WHERE status = 'batal';

-- Satu baris = satu nomor terpakai. Batal surat = hapus baris = nomor bisa diambil lagi.
-- seq NULL artinya jenis surat ini tidak memakai nomor urut (mis. dokumen hanya pakai ref_no mitra).
CREATE TABLE number_usage (
    id          BIGSERIAL PRIMARY KEY,
    category_id BIGINT NOT NULL REFERENCES letter_categories(id),
    partner_id  BIGINT REFERENCES partners(id),
    tahun       SMALLINT NOT NULL,
    seq         INTEGER NOT NULL CHECK (seq > 0),
    letter_id   BIGINT REFERENCES letters(id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- NULLS NOT DISTINCT wajib: kalau partner_id NULL (jenis tanpa mitra), NULL = NULL harus bentrok
CREATE UNIQUE INDEX number_usage_uniq
    ON number_usage (category_id, partner_id, tahun, seq) NULLS NOT DISTINCT;
CREATE INDEX number_usage_lookup ON number_usage (category_id, tahun, seq);

CREATE TABLE attachments (
    id            BIGSERIAL PRIMARY KEY,
    letter_id     BIGINT NOT NULL REFERENCES letters(id) ON DELETE CASCADE,
    original_name TEXT NOT NULL,
    stored_path   TEXT NOT NULL,              -- relatif terhadap UPLOAD_DIR, di luar webroot
    mime          TEXT NOT NULL,
    size          BIGINT NOT NULL,
    sha256        TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX attachments_letter ON attachments (letter_id);

CREATE TABLE activity_log (
    id          BIGSERIAL PRIMARY KEY,
    user_id     BIGINT REFERENCES users(id),
    aksi        TEXT NOT NULL,
    target_tabel TEXT,
    target_id   BIGINT,
    payload     JSONB,
    ip          INET,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX activity_log_time ON activity_log (created_at DESC);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Seed nilai awal dari dokumen asli yang ditemukan di D:\Indonusa
INSERT INTO settings (key, value) VALUES
    ('nama_pt',      'PT Mahakam Indonusa'),
    ('kode_pt',      'MI'),
    ('tagline',      'BEYOND INFRASTRUCTURE'),
    ('alamat',       'Jalan Ir Haji Juanda 2 No. 6 H, Samarinda 75243'),
    ('telepon',      '085 333 28 5758'),
    ('website',      'www.mahakamindonusa.co.id'),
    ('reuse_policy', 'draft_only');           -- draft_only | always

INSERT INTO partners (kode, nama) VALUES
    ('MNK', 'PT Multi Nitrotama Kimia'),
    ('BDE', 'PT Berlian Duta Energi'),
    ('MDG', 'PT Mitra Digital Globalindo');

INSERT INTO letter_categories (kode, nama, pattern, seq_pad, per_partner) VALUES
    ('SJ',  'Surat Jalan',               '{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}',          3, FALSE),
    ('SPH', 'Penawaran Harga',           '{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}',          3, FALSE),
    ('INV', 'Invoice',                   '{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}',          3, FALSE),
    ('SPP', 'Surat Perintah Penugasan',  '{KODE}-{SEQ}/{KODE_MITRA}-{KODE_PT}/{ROM}/{YYYY}', 2, TRUE);
