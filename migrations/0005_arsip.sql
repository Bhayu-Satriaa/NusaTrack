-- Arsip dokumen: surat yang sudah ada sebelum sistem ini dipakai.
-- Jenis disimpan sebagai teks bebas (bukan FK) karena surat lama bisa berjenis
-- yang belum terdaftar di master; nomor juga teks apa adanya.

CREATE TABLE archive_docs (
    id            BIGSERIAL PRIMARY KEY,
    nomor         TEXT,
    tanggal       DATE,
    jenis         TEXT,
    tujuan        TEXT,
    keterangan    TEXT,
    original_name TEXT NOT NULL,
    stored_path   TEXT NOT NULL,
    mime          TEXT NOT NULL,
    size          BIGINT NOT NULL,
    sha256        TEXT NOT NULL,
    created_by    BIGINT NOT NULL REFERENCES users(id),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX archive_docs_tanggal ON archive_docs (tanggal DESC NULLS LAST);
CREATE INDEX archive_docs_nomor ON archive_docs (nomor);
