# WarClip — Dokumentasi Penggunaan

WarClip adalah aplikasi Windows ringan untuk merekam war FiveM. Cara kerjanya mirip Medal: aplikasi terus merekam layar di background, dan saat ada momen bagus kamu tekan satu tombol untuk menyimpan beberapa detik terakhir sebagai clip. Dibangun dengan Tauri (Rust + web UI) dan FFmpeg, supaya jauh lebih enteng dari OBS atau Medal.

---

## 1. Persiapan

**Kebutuhan:** Windows 10/11, FFmpeg 6 atau lebih baru (di PATH, atau isi lokasinya di Pengaturan), Node.js, dan Rust.

**Menjalankan dari source:**

```powershell
cd "C:\Users\ACER PREDATOR\Documents\ALTAF\PROJECT\warclip"
npm install
npm run dev
```

Build installer: `npm run build`.

**Peluncuran pertama:**
1. WarClip meminta nama pengirim (dipakai saat kirim clip ke Discord).
2. WarClip mendeteksi sistem otomatis: encoder GPU (NVIDIA/AMD/Intel, cadangannya CPU), cara tangkap layar, resolusi, dan bitrate. Kamu tidak perlu mengatur apa-apa.
3. Setelah `npm run dev` pertama kali setelah update, build bisa agak lama karena library baru ikut dikompilasi.

Menutup jendela tidak mematikan aplikasi, WarClip tetap jalan di tray (ikon dekat jam). Klik ikon tray untuk membukanya lagi. Klik kanan ikon tray untuk menu: Buka WarClip, Simpan clip, Rekam manual, dan Keluar (untuk menutup aplikasi sepenuhnya).

---

## 2. Konsep dasar

| Istilah | Artinya |
|---|---|
| **Rekam otomatis (siaga)** | WarClip merekam terus ke buffer sementara. Isinya hanya N detik terakhir, sisanya dibuang otomatis. |
| **Clip** | Hasil saat kamu tekan tombol simpan: potongan N detik terakhir dari buffer, jadi file mp4. |
| **Rekam manual** | Merekam terus dari saat kamu mulai sampai kamu stop, untuk war panjang. |
| **Tanda momen** | Penanda waktu yang kamu tekan saat rekam panjang, muncul sebagai garis di timeline editor. |

Clip disimpan di `Videos\WarClip` (bisa diganti di Pengaturan).

---

## 3. Tombol pintas

| Tombol | Fungsi |
|---|---|
| **F9** | Simpan clip dari buffer. |
| **F10** | Mulai / stop rekam manual. |
| **F8** | Tandai momen penting saat rekam manual. |

Semua tombol bisa diganti di **Pengaturan**: klik kotak tombolnya, lalu tekan tombol baru. Esc membatalkan. Tombol yang bentrok akan ditolak.

Saat clip tersimpan, WarClip membunyikan bip dan menampilkan notifikasi kecil di pojok kanan atas layar.

---

## 4. Halaman Rekam (Beranda)

- Tombol utama **Aktifkan / Matikan Rekam Otomatis**.
- Bar **"Rekaman tersimpan sementara"** menunjukkan seberapa penuh buffer.
- **Level suara** (dua bar): *Suara game* dan *Mikrofon*. Hijau "masuk" berarti ada suara dalam 3 detik terakhir, kuning "diam" berarti tidak ada. Peringatan seperti "perangkat tidak ditemukan" muncul di bawahnya.
- Pilihan **Kualitas**: Hemat (file kecil), Standar (seimbang), Tinggi (paling tajam, file besar).
- Tiga kartu tombol: simpan clip, rekam manual, tandai momen.

Pakai level suara untuk mengecek rekaman sebelum mulai war: kalau bar bergerak, suara masuk ke clip.

---

## 5. Clip saya

Daftar clip dalam bentuk kartu dengan thumbnail. Dari sini kamu bisa:

- **Tag dan favorit.** Tag cepat: kill, war, lucu, fail, atau tulis sendiri. Clip favorit tidak ikut terhapus oleh auto-hapus. Daftar bisa difilter berdasarkan favorit atau tag.
- **Pilih banyak clip** lalu hapus sekaligus.
- **Buka editor** dengan klik clip.

### Editor clip

- **Putar dan geser:** tombol −60 / −10 / −2 / +2 / +10 / +60 detik.
- **Potong cepat:** tandai awal dan akhir, lalu simpan. Hasil potongan tidak di-render ulang, jadi sangat cepat. Karena itu titik potong bisa bergeser sekitar 2 detik ke titik terdekat.
- **Potong beberapa bagian lalu gabung:** pilih beberapa segmen dan gabungkan jadi satu video.
- **Timeline momen:** tanda F8 muncul sebagai garis oranye. Klik garis, atau pakai tombol sebelumnya/berikutnya, untuk loncat ke momen itu (mundur 3 detik supaya terlihat awalnya).
- **Ganti nama** clip.
- **Ekspor vertikal 9:16** untuk TikTok, Shorts, atau Reels:
  - *Fit*: video utuh di tengah, latar buram di atas dan bawah.
  - *Crop*: dipotong memenuhi layar vertikal.
  Hasilnya file baru bernama `<nama>_9x16.mp4` dengan tag `vertikal`. Proses ini butuh beberapa detik sampai menit, tergantung panjang clip dan GPU.
- **Salin ke clipboard**, juga versi di bawah 10 MB yang pas untuk Discord.
- **Kirim ke Discord** (lihat bagian 8).

---

## 6. Rekam manual dan tanda momen

Untuk war panjang yang tidak cukup dengan satu buffer:

1. Tekan **F10** untuk mulai merekam.
2. Selama war, tekan **F8** setiap ada momen penting.
3. Tekan **F10** lagi untuk berhenti. Rekaman disimpan sebagai clip.
4. Buka clip di editor. Semua tanda F8 tampil di timeline, jadi kamu tidak perlu menonton ulang dari awal.

Kalau WarClip tertutup paksa atau komputer mati saat merekam manual, rekaman sebagian akan dipulihkan otomatis jadi clip bertanda "dipulihkan" saat WarClip dibuka lagi.

---

## 7. Pengaturan

### Rekam

| Pengaturan | Penjelasan |
|---|---|
| **Panjang clip** | Berapa detik terakhir yang disimpan saat F9 (default 45). Ada opsi "simpan semua" (tanpa batas). |
| **Panjang buffer** | Berapa lama rekaman ditahan sementara. Otomatis ikut naik kalau panjang clip lebih besar. |
| **Rekam beberapa detik sesudah tombol** | Default 3 detik. Berguna kalau kamu telat menekan tombol, jadi detik setelah momen ikut masuk clip. |
| **Bunyi bip** | Bunyi saat clip tersimpan. |
| **Notifikasi kecil** | Kartu kecil di pojok layar. Jendelanya tidak mengambil fokus dan tembus klik. Kalau game fullscreen eksklusif, notifikasi bisa tidak tampil. |

### Penyimpanan

- **Lokasi simpan** clip.
- **Batas ukuran folder (GB):** clip lama dihapus otomatis kalau total melebihi batas. Clip favorit aman. Isi 0 untuk tanpa batas.

### Otomatis dari event kill/death

WarClip membuka server lokal di `127.0.0.1:47890`. Resource FiveM `fivem-resource/warclip-events` mengirim event ke alamat itu, lalu clip tersimpan otomatis.

1. Pasang folder `warclip-events` di server FiveM kamu, lalu tambahkan `ensure warclip-events`.
2. Di Pengaturan WarClip, aktifkan event dan pilih kill dan/atau death.

### Lanjutan

| Pengaturan | Penjelasan |
|---|---|
| **FPS** | Frame per detik rekaman. |
| **Suara game / sistem** | Output Windows yang direkam. Default "Output bawaan Windows". Pilih output lain kalau kamu pakai headset atau speaker yang bukan bawaan. |
| **Mikrofon** | Mikrofon yang dicampur ke clip. Default mikrofon bawaan. |
| **Cara lama (DirectShow)** | Jalur audio lama yang butuh Stereo Mix atau perangkat virtual. Hanya untuk cadangan. |
| **Mesin video, cara tangkap, monitor, lokasi ffmpeg** | Terisi otomatis dari deteksi. Tidak perlu diubah. |

---

## 8. Kirim ke Discord

Clip bisa dikirim langsung dari aplikasi ke channel atau thread Discord.

- Clip yang melebihi 10 MB dikompres otomatis sampai muat.
- Pilih thread tujuan dari dropdown.
- Pesan memakai nama pengirim yang kamu isi saat pertama kali.
- Pengaturan Discord (webhook dan relay) bersifat terkunci dan diisi oleh pengelola. Jangan bagikan webhook atau token ke orang lain. Kalau pernah terbagikan, reset di Discord.

---

## 9. Suara: cara kerja dan pemecahan masalah

WarClip merekam suara game langsung dari output Windows (WASAPI loopback), tanpa perangkat virtual, dan mikrofon dari input Windows. Keduanya dicampur jadi satu track audio.

**Suara game "diam":**
- Pastikan ada suara yang benar-benar keluar dari output yang dipilih.
- Kalau kamu pakai headset atau speaker bukan bawaan, pilih output itu di Pengaturan > Lanjutan > Suara game / sistem.

**Mikrofon "diam" atau "perangkat tidak ditemukan":**
- Cek mic terpasang dan tidak dimatikan di pengaturan suara Windows.
- Pilih mikrofon yang benar di Pengaturan.
- Cek izin mikrofon di Windows: Settings > Privacy > Microphone.

**Clip tidak ada suaranya:**
- Cek level suara di Beranda sebelum merekam.
- Kalau tetap bermasalah, buka `Videos\WarClip\.buffer\audio.log` dan `ffmpeg.log` (ada selama rekam otomatis aktif). Isinya menjelaskan perangkat mana yang gagal dibuka.

Audio dan video bisa selisih sedikit (puluhan milidetik) karena keduanya direkam terpisah.

---

## 10. Masalah umum

| Masalah | Cek |
|---|---|
| "ffmpeg gagal jalan" | Pastikan ffmpeg 6+ terpasang dan lokasinya benar di Pengaturan. |
| Tombol F9 tidak bereaksi | Pastikan rekam otomatis aktif (kartu Aktif) dan tombol tidak dipakai aplikasi lain. Ganti tombol di Pengaturan kalau bentrok. |
| Clip terlalu pendek | Buffer baru terisi bertahap setelah rekam otomatis dinyalakan. Lihat bar "Rekaman tersimpan sementara". |
| Game terasa berat | Turunkan kualitas ke Hemat atau FPS ke 30. Pastikan encoder-nya GPU, bukan "CPU x264 (berat)". |
| Notifikasi tidak muncul | Game kemungkinan fullscreen eksklusif. Pakai windowed atau borderless. |
| Setelah update aplikasi tidak mau jalan | Tutup WarClip sepenuhnya (termasuk tray), lalu jalankan lagi. |

---

## 11. Lokasi file

| Apa | Di mana |
|---|---|
| Clip | `Videos\WarClip` |
| Buffer sementara dan log | `Videos\WarClip\.buffer` (dihapus saat rekam otomatis dimatikan) |
| Tag, favorit, tanda momen | `clips_meta.json` di folder clip |
| Pengaturan | file konfigurasi aplikasi WarClip |
