-- Nomor boleh dipakai ulang setelah surat dibatalkan, jadi keunikan nomor
-- hanya berlaku untuk surat yang tidak batal.

ALTER TABLE letters DROP CONSTRAINT IF EXISTS letters_nomor_key;

CREATE UNIQUE INDEX letters_nomor_aktif
    ON letters (nomor)
    WHERE status <> 'batal';
