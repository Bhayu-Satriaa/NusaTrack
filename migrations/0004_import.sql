-- Staging impor data lama. Baris masuk dulu ke sini supaya bisa dicek per baris
-- sebelum benar-benar disimpan ke letters.

CREATE TABLE import_batches (
    id          BIGSERIAL PRIMARY KEY,
    user_id     BIGINT NOT NULL REFERENCES users(id),
    nama_file   TEXT NOT NULL,
    total_baris INTEGER NOT NULL DEFAULT 0,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    committed_at TIMESTAMPTZ
);

CREATE TABLE import_rows (
    id           BIGSERIAL PRIMARY KEY,
    batch_id     BIGINT NOT NULL REFERENCES import_batches(id) ON DELETE CASCADE,
    baris_ke     INTEGER NOT NULL,
    tanggal      DATE,
    kategori_id  BIGINT REFERENCES letter_categories(id),
    partner_id   BIGINT REFERENCES partners(id),
    nomor        TEXT,
    seq          INTEGER,
    tahun        SMALLINT,
    tujuan       TEXT,
    keterangan   TEXT,
    arsip_url    TEXT,
    error        TEXT,
    letter_id    BIGINT REFERENCES letters(id)
);
CREATE INDEX import_rows_batch ON import_rows (batch_id, baris_ke);
