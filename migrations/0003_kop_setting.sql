-- Setelan kop surat & penanda tangan, diambil dari dokumen asli di D:\Indonusa
INSERT INTO settings (key, value) VALUES
    ('kota',          'Samarinda'),
    ('penandatangan', 'Rizqi Mahendra'),
    ('jabatan_ttd',   'Direktur')
ON CONFLICT (key) DO NOTHING;
