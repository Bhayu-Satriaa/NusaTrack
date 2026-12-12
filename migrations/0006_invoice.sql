-- Invoice: dokumen tagihan yang terbit dari sistem ini.
-- Semua nominal disimpan sebagai rupiah bulat (BIGINT). Invoice IDR tidak
-- memakai sen, dan bilangan bulat menghindari galat pembulatan PPN.

CREATE TABLE invoices (
    id              BIGSERIAL PRIMARY KEY,
    letter_id       BIGINT NOT NULL UNIQUE REFERENCES letters(id) ON DELETE CASCADE,
    nama_klien      TEXT NOT NULL,
    alamat_klien    TEXT,
    npwp_klien      TEXT,
    ref_mitra       TEXT,                        -- No SPK / PO dari klien
    dpp             BIGINT NOT NULL,             -- dasar pengenaan pajak
    ppn_rate        SMALLINT NOT NULL DEFAULT 11,
    ppn             BIGINT NOT NULL,
    total           BIGINT NOT NULL,
    terbilang       TEXT NOT NULL,
    tempo_hari      SMALLINT NOT NULL DEFAULT 3,
    rekening        TEXT,
    idempotency_key TEXT UNIQUE DEFAULT NULL,     -- cegah invoice dobel saat bot retry
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE invoice_items (
    id           BIGSERIAL PRIMARY KEY,
    invoice_id   BIGINT NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    urutan       SMALLINT NOT NULL,
    deskripsi    TEXT NOT NULL,
    qty          BIGINT NOT NULL CHECK (qty > 0),
    satuan       TEXT,
    harga_satuan BIGINT NOT NULL CHECK (harga_satuan >= 0),
    jumlah       BIGINT NOT NULL
);
CREATE INDEX invoice_items_invoice ON invoice_items (invoice_id, urutan);

-- Token untuk bot / integrasi. Yang disimpan hanya hash-nya.
CREATE TABLE api_tokens (
    id           BIGSERIAL PRIMARY KEY,
    nama         TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    aktif        BOOLEAN NOT NULL DEFAULT TRUE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ
);

-- Data rekening & pajak yang dipakai template invoice.
INSERT INTO settings (key, value) VALUES
    ('bank_nama',       'BNI Cab Samarinda'),
    ('bank_rekening',   '2888 2828 86'),
    ('bank_atas_nama',  'PT Mahakam Indonusa'),
    ('npwp_pt',         ''),
    ('ppn_rate',        '11'),
    ('tempo_hari',      '3')
ON CONFLICT (key) DO NOTHING;
