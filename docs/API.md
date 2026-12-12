# API NusaTrack v1

Dipakai bot/Hermes untuk menerbitkan invoice tanpa membuka web.
Auth: **Bearer token**. Token dibuat di server, hanya hash-nya yang disimpan.

```bash
# buat token (sekali per integrasi)
nusatrack api-token hermes-bot
# -> mencetak token 48 karakter. Simpan di .env, tidak bisa dilihat lagi.
```

## POST /api/v1/invoices

Header:
```
Authorization: Bearer <token>
Content-Type: application/json
Idempotency-Key: <uuid>        # opsional tapi wajib untuk bot
```

Body:
```json
{
  "tanggal": "2026-12-12",
  "klien": {
    "nama": "Politeknik Pertanian Negeri Samarinda",
    "alamat": "Jl. Samratulangi, Samarinda",
    "npwp": "01.234.567.8-901.000"
  },
  "ref_mitra": "083/MDG-MKM/IX/2024",
  "tempo_hari": 3,
  "ppn_rate": 11,
  "items": [
    { "deskripsi": "Termin III Service - Perumahan Borneo SKM", "qty": 1, "satuan": "lot", "harga": 22474620 },
    { "deskripsi": "Termin III Material - Perumahan Borneo SKM", "qty": 1, "satuan": "lot", "harga": 2087044 }
  ],
  "keterangan": "Termin III MyRepublic EMR Samarinda"
}
```

Respons `200`:
```json
{
  "nomor": "INV/MI/004/XII/2026",
  "invoice_id": 1,
  "letter_id": 18,
  "dpp": 24561664,
  "ppn": 2701783,
  "total": 27263447,
  "terbilang": "Dua puluh tujuh juta dua ratus enam puluh tiga ribu empat ratus empat puluh tujuh rupiah",
  "pdf_url": "/api/v1/invoices/1/pdf",
  "idempotent": false
}
```

### Jaminan yang dipegang server
- **Nomor** terbit dari mesin penomoran yang sama dengan web (`INV/MI/00X/…`), bukan counter terpisah.
- **Semua nominal dihitung server**: `dpp = Σ(qty × harga)`, `ppn = round(dpp × ppn_rate / 100)`, `total = dpp + ppn`, `terbilang` digenerate. Pemanggil tidak boleh mengirim total.
- **Idempotency-Key**: permintaan ulang dengan key sama mengembalikan invoice yang sama (`"idempotent": true`), tidak membuat nomor baru. Aman untuk retry bot.
- Surat terbit dengan status **draft** dan langsung tampil di web + menu Surat.
- Gagal di tengah proses → transaksi rollback, tidak ada nomor bocor.

### Kode error
| Kode | Arti |
|---|---|
| 401 | token tidak ada / salah |
| 400 | validasi: klien kosong, items kosong, qty ≤ 0, harga < 0, tanggal salah format |
| 409 | Idempotency-Key sudah dipakai invoice lain |
| 500 | gangguan internal |

## GET /api/v1/invoices/{id}/pdf

Header sama (`Authorization: Bearer`). Mengembalikan `application/pdf` dengan kop, tabel item, DPP, PPN, total, terbilang, rekening, dan blok tanda tangan.

## Catatan pembulatan PPN

PPN dihitung dari **DPP total**, dibulatkan ke rupiah terdekat — praktik yang benar untuk dokumen pajak.

Invoice lama di spreadsheet menghitung PPN **per baris** lalu menjumlahkan, dan di satu baris memotong desimal (229.574,84 → 229.574). Akibatnya total bisa beda **1 rupiah** dari dokumen lama (27.263.446 vs 27.263.447). Kalau perusahaan ingin persis mengikuti cara spreadsheet, bilang — bisa ditambah setelan `ppn_per_item`.
