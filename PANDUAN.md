# Panduan Pengguna WarClip

WarClip adalah aplikasi untuk merekam war FiveM dengan ringan. Aplikasi ini merekam layar terus-menerus di background. Saat ada momen bagus, kamu tekan satu tombol, dan beberapa detik terakhir langsung tersimpan jadi clip. Tidak perlu merekam semuanya lalu memotong sendiri.

---

## Mulai cepat (3 langkah)

1. **Buka WarClip.** Saat pertama kali, isi nama kamu. Aplikasi mengatur sisanya sendiri (kartu grafis, resolusi, kualitas).
2. **Klik "Aktifkan Rekam Otomatis"** di halaman Rekam. Lingkaran berubah hijau dan tertulis **Aktif**.
3. **Main seperti biasa. Kalau ada momen bagus, tekan F9.** Clip tersimpan dan muncul bip serta notifikasi kecil di pojok kanan atas.

Clip ada di halaman **Clip saya**, dan filenya di folder `Videos\WarClip`.

> Menutup jendela WarClip tidak mematikannya. Aplikasi tetap merekam dari tray (ikon dekat jam). Klik ikon itu untuk membuka lagi.

---

## Tombol yang perlu kamu hafal

| Tombol | Fungsi |
|---|---|
| **F9** | Simpan clip (beberapa detik terakhir) |
| **F10** | Mulai / berhenti rekam manual (untuk war panjang) |
| **F8** | Tandai momen penting saat rekam manual |

Tombol bisa diganti di **Pengaturan**: klik kotak tombolnya, lalu tekan tombol baru. Tekan Esc untuk membatalkan.

---

## Dua cara merekam

### 1. Rekam otomatis + F9 (paling sering dipakai)
WarClip menyimpan beberapa menit terakhir secara sementara. Tekan **F9** saat ada momen bagus, dan bagian terakhir tersimpan jadi clip. Cocok untuk kill, clutch, atau momen lucu.

Clip baru bisa disimpan kalau buffer sudah terisi. Lihat bar **"Rekaman tersimpan sementara"** di halaman Rekam.

### 2. Rekam manual (untuk war panjang)
1. Tekan **F10** untuk mulai.
2. Selama war, tekan **F8** setiap ada momen penting.
3. Tekan **F10** lagi untuk berhenti. Seluruh rekaman tersimpan jadi satu clip.
4. Buka clip itu. Tanda F8 muncul sebagai garis oranye di timeline, jadi kamu bisa loncat langsung ke momennya.

Kalau WarClip atau komputer mati mendadak saat merekam manual, rekamannya dipulihkan otomatis saat WarClip dibuka lagi.

---

## Mengecek suara sebelum main

Di halaman **Rekam** ada dua bar suara:

- **Suara game**: suara yang keluar dari speaker atau headset kamu.
- **Mikrofon**: suara kamu.

Tulisan hijau **masuk** artinya suara sedang terekam. Kuning **diam** artinya tidak ada suara dalam 3 detik terakhir. Tes dengan memutar suara dan bicara ke mic. Kalau bar bergerak, suara ikut masuk ke clip.

Kalau suara game diam padahal ada suara: buka **Pengaturan > Lanjutan > Suara game / sistem**, lalu pilih speaker atau headset yang sedang kamu pakai.

---

## Halaman Clip saya

Semua clip tampil sebagai kartu. Yang bisa kamu lakukan:

- **Beri tag** (kill, war, lucu, fail, atau tulis sendiri) dan **tandai favorit**. Gunakan filter untuk mencari cepat.
- **Pilih beberapa clip** lalu hapus sekaligus.
- **Klik sebuah clip** untuk membuka editor.

### Di dalam editor

| Fitur | Cara pakai |
|---|---|
| **Geser video** | Tombol −60, −10, −2, +2, +10, +60 detik. |
| **Potong** | Tandai awal dan akhir, lalu simpan. Sangat cepat. Titik potong bisa bergeser sekitar 2 detik. |
| **Potong beberapa bagian lalu gabung** | Pilih beberapa bagian dan gabungkan jadi satu video. |
| **Loncat ke momen** | Klik garis oranye di timeline, atau pakai tombol momen sebelumnya/berikutnya. |
| **Ganti nama** | Klik ikon ganti nama, ketik nama baru. |
| **Ekspor vertikal 9:16** | Untuk TikTok, Shorts, Reels. Pilih *Fit* (video utuh dengan latar buram) atau *Crop* (dipotong memenuhi layar). Hasilnya file baru berakhiran `_9x16`. Prosesnya butuh waktu, tergantung panjang clip. |
| **Salin** | Menyalin clip ke clipboard, termasuk versi di bawah 10 MB yang pas untuk Discord. |
| **Kirim ke Discord** | Kirim clip ke thread yang dipilih. Clip di atas 10 MB dikompres otomatis. |

---

## Pengaturan yang berguna

| Pengaturan | Penjelasan |
|---|---|
| **Kualitas** | Hemat (file kecil), Standar (seimbang), Tinggi (paling tajam, file besar). Standar cukup untuk kebanyakan orang. |
| **Panjang clip** | Berapa detik terakhir yang disimpan saat F9. Bisa juga "simpan semua". |
| **Rekam beberapa detik sesudah tombol** | Kalau telat menekan F9, detik sesudah momen ikut masuk clip. Default 3 detik. |
| **Batas ukuran folder** | Clip lama dihapus otomatis kalau folder melebihi batas. Clip favorit tidak ikut terhapus. Isi "tanpa batas" untuk mematikan. |
| **Bunyi bip** dan **Notifikasi kecil** | Nyalakan atau matikan tanda saat clip tersimpan. |
| **FPS** | Turunkan ke 30 kalau game terasa berat. |
| **Suara game / Mikrofon** | Pilih perangkat suara yang dipakai. Defaultnya bawaan Windows. |

Pengaturan lain (mesin video, cara tangkap layar, lokasi ffmpeg) terisi otomatis dan sebaiknya tidak diubah.

---

## Clip otomatis saat kill atau death (opsional)

Kalau server FiveM kamu memasang resource `warclip-events`, clip bisa tersimpan sendiri saat kamu kill atau mati. Aktifkan di Pengaturan dan pilih kill dan/atau death. Minta pemilik server untuk memasang resource-nya.

---

## Kalau ada masalah

| Masalah | Solusi |
|---|---|
| F9 tidak bereaksi | Pastikan WarClip dalam keadaan **Aktif**. Kalau tombol bentrok dengan aplikasi lain, ganti tombolnya di Pengaturan. |
| Clip terlalu pendek | Buffer baru terisi bertahap setelah rekam otomatis dinyalakan. Tunggu bar penuh. |
| Clip tidak ada suaranya | Cek bar suara di halaman Rekam sebelum main, lalu pilih perangkat yang benar di Pengaturan. Cek juga izin mikrofon di Windows (Settings > Privacy > Microphone). |
| Game terasa berat | Turunkan Kualitas ke Hemat atau FPS ke 30. |
| Notifikasi kecil tidak muncul | Game kemungkinan fullscreen eksklusif. Pakai windowed atau borderless. |
| Muncul pesan "ffmpeg gagal jalan" | Pastikan FFmpeg terpasang, lalu isi lokasinya di Pengaturan. |
| Aplikasi aneh setelah update | Tutup WarClip sepenuhnya lewat menu tray (klik kanan > Keluar), lalu buka lagi. |

Kalau suara tetap bermasalah, kirim file `audio.log` dan `ffmpeg.log` dari `Videos\WarClip\.buffer` (ada selama rekam otomatis aktif) ke pengembang.

---

## Lokasi file

- **Clip**: `Videos\WarClip`
- **Tag, favorit, dan tanda momen**: tersimpan otomatis di folder clip.
- **Menu tray** (klik kanan ikon): Buka WarClip, Simpan clip, Rekam manual, Keluar.
