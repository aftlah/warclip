# WarClip relay (PHP)

1. Discord Developer Portal → New Application → Bot → Reset Token (simpan, jangan dibagikan).
   Undang bot lewat OAuth2 → URL Generator: scope `bot`, izin **View Channels**, **Read Message History**, **Create Public Threads**.
2. Upload folder ini ke hosting, mis. `public_html/warclip/` (wajib HTTPS, PHP 8 + cURL).
3. Salin `config.example.php` jadi `config.php`, isi token, guild_id, channel_id, dan `app_key` acak.
4. Tes di browser tidak bisa (butuh header kunci). Isi di WarClip: Pengaturan → Discord → URL relay + kunci, lalu klik "Muat thread".
