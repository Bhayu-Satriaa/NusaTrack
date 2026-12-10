# Panduan NusaTrack — Sistem Penomoran Surat PT Mahakam Indonusa

Satu halaman untuk pemakai. Bagian teknis ada di `README.md`.

## Masuk
Buka alamat sistem, masukkan email dan password. Lupa password? Minta admin
mereset lewat server:

```bash
nusatrack set-password email@mahakamindonusa.co.id
```

## Alur harian

**1. Ambil nomor** — menu *Ambil Nomor*
Pilih jenis surat, mitra (wajib untuk SPP), tanggal surat, dan tujuan.
Nomor langsung terbit saat tombol ditekan. Bulan dan tahun di nomor diambil
dari **tanggal surat**, bukan tanggal hari ini.

**2. Cetak** — buka detail surat, tombol *Cetak PDF*
PDF memakai kop resmi. Tanda tangan basah dibubuhkan setelah dicetak,
lalu hasil scan diunggah lewat bagian *Lampiran*.

**3. Tandai terkirim** — setelah surat diserahkan ke mitra
Ini penting: nomor yang sudah terkirim tidak bisa dipakai surat lain
(selama setelan `draft_only`). Kalau belum ditandai, nomornya masih dianggap draft.

**4. Batalkan** — kalau surat gagal/rusak
Nomor dibebaskan dan bisa dipakai surat berikutnya. Lihat bagian
*Kebijakan nomor batal* di bawah.

**5. Lampiran** — PDF, JPG, PNG, atau DOCX, maksimal 10 MB
Isinya bebas: scan surat bertanda tangan, dokumen pendukung, foto barang.

## Aturan nomor (penting)

Nomor punya bentuk tetap per jenis surat:

| Jenis | Contoh | Arti |
|---|---|---|
| SJ, SPH, INV | `INV/MI/003/X/2026` | jenis / kode PT / urutan ke-3 / Oktober / 2026 |
| SPP | `SPP-01/MNK-MI/VIII/2024` | SPP urutan ke-1 untuk mitra MNK / Agustus / 2024 |

- Nomor urut **reset setiap tahun**.
- SPP diurutkan **per mitra**; SJ/SPH/INV diurutkan bersama untuk semua mitra.
- Urutan mengikuti **tanggal surat**. Surat bertanggal Oktober bisa terbit
  setelah surat November — nomornya tetap masuk kelompok bulan Oktober.

## Kebijakan nomor batal (Pengaturan)

- **draft_only** (disarankan) — nomor bisa dipakai ulang hanya kalau surat masih
  *draft*. Surat yang sudah ditandai *terkirim* lalu dibatalkan: nomornya hangus.
  Alasannya: nomor yang sudah dipegang mitra tidak boleh muncul di surat lain.
- **always** — nomor selalu bisa dipakai ulang, termasuk surat terkirim.
  Pakai hanya kalau kantor memang butuh nomor rapat tanpa lubang.

## Impor data lama

Menu *Impor*. Ekspor dulu Google Sheet ke CSV (File → Download → Comma separated
values), lalu unggah. Sistem menampilkan **pratinjau per baris** sebelum
menyimpan apa pun:

- baris hijau = siap
- baris merah = bermasalah (nomor kosong, jenis surat belum ada di master,
  nomor sudah dipakai, tanggal tidak dikenali)

Perbaiki di CSV atau tambahkan jenis suratnya di menu *Jenis*, lalu unggah ulang.
Nomor lama dipakai apa adanya — tidak digenerate ulang.

## Menu lain

- **Jenis** — tambah/ubah jenis surat, pattern nomor, jumlah digit urutan.
  Mengubah pattern hanya mempengaruhi nomor baru.
- **Mitra** — daftar mitra + kodenya (dipakai di nomor SPP).
- **Pengaturan** — identitas PT di kop, nama/jabatan penandatangan di PDF,
  dan kebijakan nomor batal.
- **Log** — catatan semua aksi: siapa, kapan, dari IP mana.

## Kalau ada masalah

| Gejala | Cek |
|---|---|
| Nomor dobel | tidak mungkin terjadi; ada kunci di database. Laporkan |
| PDF tanpa kop | pastikan folder `static/kop/` ada saat deploy |
| Login ditolak "terlalu banyak percobaan" | tunggu 15 menit, atau reset password |
| Unggah ditolak | cek tipe file (PDF/JPG/PNG/DOCX) dan ukuran (< 10 MB) |
| Nomor tidak bisa dipakai ulang | surat sudah *terkirim*, dan policy = draft_only |
