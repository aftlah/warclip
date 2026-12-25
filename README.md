# WarClip
Replay-buffer clipper ringan untuk war FiveM (Tauri v2 + FFmpeg).

Setup (Windows):
1. Install Rust, Node, dan ffmpeg 6+ (taruh di PATH atau isi path di Pengaturan)
2. `npm install`
3. `npm run icon`
4. `npm run dev`  (build: `npm run build`)

Default: F9 simpan clip, F10 start/stop record. Output: Videos\WarClip

## Fitur
- Siaga (replay buffer) + clip hotkey, rekam penuh, deteksi sistem otomatis
- Tag, favorit, auto-hapus clip lama (favorit aman), trim cepat, salin ke clipboard (+ versi 10 MB)
- Tray, siaga otomatis saat FiveM jalan, bip, rekam beberapa detik setelah tombol
- Clip otomatis dari event kill/death: pasang `fivem-resource/warclip-events` di server FiveM (`ensure warclip-events`), lalu aktifkan di Pengaturan
