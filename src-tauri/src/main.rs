#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

static POPUP_ON: AtomicBool = AtomicBool::new(true);
static POPUP_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Notifikasi kecil di pojok kanan atas layar utama. Jendelanya tidak mengambil fokus dan tembus klik,
/// jadi game tidak terganggu. kind: ok | rec | mark.
fn pop(app: &AppHandle, kind: &str, text: &str) {
    if !POPUP_ON.load(Ordering::Relaxed) {
        return;
    }
    let Some(w) = app.get_webview_window("toast") else { return };
    if let Ok(Some(m)) = app.primary_monitor() {
        let sf = m.scale_factor();
        let x = m.position().x as f64 + m.size().width as f64 - 344.0 * sf;
        let y = m.position().y as f64 + 48.0 * sf;
        let _ = w.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
    }
    let _ = w.show();
    let _ = app.emit_to("toast", "pop", serde_json::json!({ "kind": kind, "text": text }));
    let gen = POPUP_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    let app2 = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(2800));
        if POPUP_GEN.load(Ordering::Relaxed) == gen {
            if let Some(w) = app2.get_webview_window("toast") {
                let _ = w.hide();
            }
        }
    });
}

fn create_popup_window(app: &tauri::App) {
    let w = tauri::WebviewWindowBuilder::new(app, "toast", tauri::WebviewUrl::App("toast.html".into()))
        .inner_size(332.0, 76.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build();
    if let Ok(w) = w {
        let _ = w.set_ignore_cursor_events(true);
    }
}

/// Panjang tiap segmen buffer (detik). Granularitas clip = nilai ini.
const SEG_SECS: u64 = 2;

// ───────────────────────── Settings ─────────────────────────

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    ffmpeg_path: String,
    /// h264_nvenc | h264_amf | h264_qsv | libx264
    encoder: String,
    /// ddagrab (GPU, Win8+, ffmpeg 6+) | gdigrab (fallback)
    capture: String,
    monitor: u32,
    fps: u32,
    /// hemat | standar | tinggi (bitrate dihitung otomatis dari resolusi + fps)
    quality: String,
    bitrate_kbps: u32,
    screen_w: u32,
    screen_h: u32,
    /// true setelah deteksi otomatis berhasil minimal sekali
    configured: bool,
    buffer_secs: u32,
    clip_secs: u32,
    out_dir: String,
    /// nama device dshow untuk audio (kosong = tanpa audio)
    audio_device: String,
    /// mikrofon (opsional), dicampur dengan audio_device (suara game)
    mic_device: String,
    /// audio native (WASAPI): suara game/sistem. "default" = output bawaan Windows, "" = mati, atau nama perangkat output
    game_audio: String,
    /// audio native: mikrofon. "default" = mikrofon bawaan, "" = mati, atau nama perangkat input
    mic_name: String,
    /// true = pakai jalur lama DirectShow (audio_device / mic_device)
    audio_legacy: bool,
    hotkey_clip: String,
    hotkey_record: String,
    /// notifikasi kecil di pojok layar (di atas game) saat clip tersimpan, record, tanda momen
    popup: bool,
    /// tombol penanda momen (saat rekam panjang); kosong = nonaktif
    hotkey_mark: String,
    /// siaga otomatis menyala saat FiveM jalan, mati saat ditutup
    auto_game: bool,
    /// bunyi bip saat clip tersimpan / record mulai-stop
    sound: bool,
    /// detik tambahan yang direkam SETELAH tombol clip ditekan
    after_secs: u32,
    /// batas ukuran folder clip (GB); 0 = tanpa batas. Clip favorit tidak pernah dihapus.
    max_gb: u32,
    /// terima event kill/death dari resource FiveM lewat localhost
    event_on: bool,
    event_port: u16,
    event_kill: bool,
    event_death: bool,
    /// URL webhook Discord (channel induk dari thread tujuan). Anggap seperti password.
    discord_webhook: String,
    /// batas upload server Discord (MB): 10 default, 25 / 50 / 100 untuk server boost
    discord_mb: u32,
    /// alamat relay di hosting (daftar & pembuatan thread)
    relay_url: String,
    /// kunci app untuk relay
    relay_key: String,
    /// nama pengirim yang tampil di Discord (mis. "DTF - Cherr")
    player_name: String,
}

impl Default for Settings {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        Self {
            ffmpeg_path: "ffmpeg".into(),
            encoder: "h264_nvenc".into(),
            capture: "ddagrab".into(),
            monitor: 0,
            fps: 60,
            quality: "standar".into(),
            bitrate_kbps: 12000,
            screen_w: 1920,
            screen_h: 1080,
            configured: false,
            buffer_secs: 60,
            clip_secs: 45,
            out_dir: format!("{}\\Videos\\WarClip", home),
            audio_device: String::new(),
            mic_device: String::new(),
            game_audio: "default".into(),
            mic_name: "default".into(),
            audio_legacy: false,
            hotkey_clip: "F9".into(),
            hotkey_record: "F10".into(),
            hotkey_mark: "F8".into(),
            popup: true,
            auto_game: false,
            sound: true,
            after_secs: 3,
            max_gb: 0,
            event_on: false,
            event_port: 47890,
            event_kill: true,
            event_death: false,
            discord_webhook: String::new(),
            discord_mb: 10,
            relay_url: String::new(),
            relay_key: String::new(),
            player_name: String::new(),
        }
    }
}

// ───────────────────────── Auto-detect ─────────────────────────

/// Hitung bitrate otomatis dari resolusi, fps, dan preset kualitas.
fn finalize(s: &mut Settings) {
    let bpp = match s.quality.as_str() {
        "hemat" => 0.06,
        "tinggi" => 0.15,
        _ => 0.10,
    };
    let kb = (s.screen_w as f64 * s.screen_h as f64 * s.fps as f64 * bpp / 1000.0) as u32;
    s.bitrate_kbps = kb.clamp(4000, 40000);
    // siaga otomatis saat FiveM dibuka sudah dinonaktifkan: siaga hanya dinyalakan manual
    s.auto_game = false;
}

fn run_ok(p: &str, args: &[&str]) -> bool {
    ff(p)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn find_ffmpeg(cur: &str) -> Option<String> {
    // ffmpeg bawaan installer (di samping WarClip.exe) didahulukan sebelum yang ada di PATH,
    // supaya versi lama di PATH tidak terpakai
    let mut c: Vec<String> = vec![cur.to_string()];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            c.push(d.join("ffmpeg.exe").to_string_lossy().to_string());
            c.push(d.join("bin").join("ffmpeg.exe").to_string_lossy().to_string());
        }
    }
    c.push("ffmpeg".into());
    if let Ok(v) = std::env::var("LOCALAPPDATA") {
        c.push(format!("{}\\Microsoft\\WinGet\\Links\\ffmpeg.exe", v));
    }
    if let Ok(v) = std::env::var("USERPROFILE") {
        c.push(format!("{}\\scoop\\shims\\ffmpeg.exe", v));
    }
    if let Ok(v) = std::env::var("ProgramFiles") {
        c.push(format!("{}\\ffmpeg\\bin\\ffmpeg.exe", v));
    }
    c.push("C:\\ffmpeg\\bin\\ffmpeg.exe".into());
    c.push("C:\\ProgramData\\chocolatey\\bin\\ffmpeg.exe".into());
    c.into_iter()
        .find(|p| run_ok(p, &["-hide_banner", "-version"]))
}

fn detect_encoder(p: &str) -> String {
    for enc in ["h264_nvenc", "h264_amf", "h264_qsv"] {
        if run_ok(
            p,
            &[
                "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                "color=c=black:s=256x256:r=30", "-t", "0.3", "-c:v", enc, "-f", "null", "-",
            ],
        ) {
            return enc.to_string();
        }
    }
    "libx264".to_string()
}

fn detect_capture(p: &str, monitor: u32) -> String {
    let src = format!("ddagrab=output_idx={}:framerate=30", monitor);
    if run_ok(
        p,
        &[
            "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", &src, "-t", "0.5",
            "-vf", "hwdownload,format=bgra", "-f", "null", "-",
        ],
    ) {
        "ddagrab".to_string()
    } else {
        "gdigrab".to_string()
    }
}

fn list_audio_names(p: &str) -> Vec<String> {
    let out = ff(p)
        .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .stdin(Stdio::null())
        .output();
    let text = match out {
        Ok(o) => String::from_utf8_lossy(&o.stderr).to_string(),
        Err(_) => return Vec::new(),
    };
    let mut names: Vec<String> = text
        .lines()
        .filter(|l| l.contains("(audio)"))
        .filter_map(|l| {
            let a = l.find('"')?;
            let b = l[a + 1..].find('"')?;
            Some(l[a + 1..a + 1 + b].to_string())
        })
        .collect();
    names.dedup();
    names
}

/// Versi aplikasi (dari Cargo.toml).
#[tauri::command]
fn app_version() -> String { env!("CARGO_PKG_VERSION").to_string() }

/// Daftar perangkat audio (dshow) untuk pilihan di Pengaturan.
/// Level suara puncak (0..1) sejak panggilan sebelumnya; None = sumber mati. Dipanggil UI ~4x/detik.
#[tauri::command]
fn audio_levels(sh: State<'_, Shared>) -> audio::Levels {
    sh.lock().unwrap().audio.as_ref().map(|a| a.levels()).unwrap_or_default()
}

/// Daftar perangkat audio native (WASAPI): output (untuk suara game) dan input (mikrofon).
#[tauri::command]
async fn list_audio_native() -> Result<audio::DeviceLists, String> {
    tauri::async_runtime::spawn_blocking(audio::list_devices)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_audio(sh: State<'_, Shared>) -> Result<Vec<String>, String> {
    let p = sh.lock().unwrap().settings.ffmpeg_path.clone();
    Ok(list_audio_names(&p))
}

/// Pilih mikrofon: nama yang memuat mic/mikrofon/headset, bukan perangkat virtual.
fn detect_mic(p: &str) -> String {
    let names = list_audio_names(p);
    let bad = ["cable", "stereo mix", "campuran", "virtual", "loopback"];
    for want in ["microphone", "mikrofon", "mic", "headset"] {
        if let Some(n) = names.iter().find(|n| {
            let l = n.to_lowercase();
            l.contains(want) && !bad.iter().any(|b| l.contains(b))
        }) {
            return n.clone();
        }
    }
    String::new()
}

fn detect_audio(p: &str) -> String {
    let names = list_audio_names(p);
    for want in ["virtual-audio-capturer", "stereo mix", "campuran stereo", "cable output"] {
        if let Some(n) = names.iter().find(|n| n.to_lowercase().contains(want)) {
            return n.clone();
        }
    }
    String::new()
}

// ───────────────────────── Engine state ─────────────────────────

struct Engine {
    child: Option<Child>,
    seg_dir: PathBuf,
    settings: Settings,
    /// index segmen awal saat record manual aktif (juga mencegah pruning)
    rec_start: Option<u64>,
    /// waktu mulai record (untuk timer UI); None = tidak sedang merekam
    rec_began: Option<Instant>,
    stop_flag: Arc<AtomicBool>,
    config_path: PathBuf,
    /// penanda momen: index segmen yang sedang ditulis saat tombol ditekan
    marks: Vec<u64>,
    /// penangkap audio native (WASAPI loopback + mikrofon) selama buffer jalan
    audio: Option<audio::Capture>,
    /// catatan/peringatan audio untuk ditampilkan di UI
    audio_note: String,
}

type Shared = Arc<Mutex<Engine>>;

fn ff(path: &str) -> Command {
    let mut c = Command::new(path);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

fn seg_path(dir: &PathBuf, i: u64) -> PathBuf {
    dir.join(format!("seg_{:06}.ts", i))
}

fn segments(dir: &PathBuf) -> Vec<u64> {
    let mut v: Vec<u64> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.strip_prefix("seg_")?.strip_suffix(".ts")?.parse().ok()
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn last_lines(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

fn build_args(s: &Settings, seg_dir: &PathBuf, audio_port: Option<u16>) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "warning", "-y"]
        .iter()
        .map(|x| x.to_string())
        .collect();
    let nv = s.encoder == "h264_nvenc";
    let dd = s.capture == "ddagrab";

    // input video
    if dd {
        a.extend(["-f", "lavfi", "-i"].map(String::from));
        a.push(format!(
            "ddagrab=output_idx={}:framerate={}:draw_mouse=0",
            s.monitor, s.fps
        ));
    } else {
        a.extend(["-f", "gdigrab", "-framerate"].map(String::from));
        a.push(s.fps.to_string());
        a.extend(["-draw_mouse", "0", "-i", "desktop"].map(String::from));
    }
    // input audio (opsional, dshow): suara game/sistem dan/atau mikrofon
    let mut auds: Vec<&str> = Vec::new();
    if s.audio_legacy {
        if !s.audio_device.is_empty() {
            auds.push(s.audio_device.as_str());
        }
        if !s.mic_device.is_empty() && s.mic_device != s.audio_device {
            auds.push(s.mic_device.as_str());
        }
    }
    // audio native: satu aliran PCM 48 kHz stereo yang sudah dicampur, dikirim lewat TCP lokal
    let native = !s.audio_legacy && audio_port.is_some();
    if let (true, Some(port)) = (native, audio_port) {
        a.extend(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"].map(String::from));
        a.push(format!("tcp://127.0.0.1:{}", port));
        a.extend(["-af", "aresample=async=1000"].map(String::from));
    }
    for d in &auds {
        a.extend(["-f", "dshow", "-audio_buffer_size", "50", "-i"].map(String::from));
        a.push(format!("audio={}", d));
    }
    if auds.len() == 2 {
        // gabungkan dua sumber jadi satu jalur audio
        a.extend(
            [
                "-filter_complex",
                "[1:a]aresample=async=1000[a1];[2:a]aresample=async=1000[a2];[a1][a2]amix=inputs=2:duration=longest:dropout_transition=0,volume=1.7[aout]",
                "-map",
                "0:v",
                "-map",
                "[aout]",
            ]
            .map(String::from),
        );
    }
    // ddagrab menghasilkan frame D3D11; hanya NVENC yang bisa langsung makan
    if dd && !nv {
        a.extend(["-vf", "hwdownload,format=bgra"].map(String::from));
    }

    let kb = s.bitrate_kbps;
    match s.encoder.as_str() {
        "h264_nvenc" => {
            a.extend(["-c:v", "h264_nvenc", "-preset", "p4", "-forced-idr", "1"].map(String::from));
        }
        "h264_amf" => {
            a.extend(["-c:v", "h264_amf", "-usage", "lowlatency"].map(String::from));
        }
        "h264_qsv" => {
            a.extend(["-c:v", "h264_qsv"].map(String::from));
        }
        _ => {
            a.extend(["-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency"].map(String::from));
        }
    }
    a.extend(["-b:v".to_string(), format!("{}k", kb)]);
    a.extend(["-maxrate".to_string(), format!("{}k", kb)]);
    a.extend(["-bufsize".to_string(), format!("{}k", kb * 2)]);
    if !(nv && dd) {
        a.extend(["-pix_fmt", "yuv420p"].map(String::from));
    }
    a.extend(["-g".to_string(), (s.fps * SEG_SECS as u32).to_string()]);
    a.extend(
        [
            "-force_key_frames".to_string(),
            format!("expr:gte(t,n_forced*{})", SEG_SECS),
        ],
    );
    if !auds.is_empty() || native {
        a.extend(["-c:a", "aac", "-b:a", "128k"].map(String::from));
    }
    a.extend(
        [
            "-f",
            "segment",
            "-segment_time",
            &SEG_SECS.to_string(),
            "-segment_format",
            "mpegts",
            "-reset_timestamps",
            "1",
        ]
        .map(String::from),
    );
    a.push(seg_dir.join("seg_%06d.ts").to_string_lossy().to_string());
    a
}

// ───────────────────────── Buffer lifecycle ─────────────────────────

fn start_engine(sh: &Shared) -> Result<(), String> {
    let mut e = sh.lock().unwrap();
    if let Some(c) = e.child.as_mut() {
        if matches!(c.try_wait(), Ok(None)) {
            return Ok(());
        }
    }
    e.child = None;

    let dir = PathBuf::from(&e.settings.out_dir).join(".buffer");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|x| format!("Gagal buat folder buffer: {}", x))?;
    let log = fs::File::create(dir.join("ffmpeg.log")).map_err(|x| x.to_string())?;

    // audio native dijalankan sebelum ffmpeg: ffmpeg yang menyambung ke port lokal ini
    let mut cap: Option<audio::Capture> = None;
    let mut note = String::new();
    if !e.settings.audio_legacy {
        match audio::start(&e.settings.game_audio, &e.settings.mic_name, dir.join("audio.log")) {
            Ok(Some((c, warns))) => {
                note = warns.join(" · ");
                cap = Some(c);
            }
            Ok(None) => {}
            Err(err) => note = format!("Audio mati: {}", err),
        }
    }
    let args = build_args(&e.settings, &dir, cap.as_ref().map(|c| c.port));
    let mut cmd = ff(&e.settings.ffmpeg_path);
    // tanpa jendela + prioritas di bawah normal: game selalu didahulukan
    #[cfg(windows)]
    cmd.creation_flags(0x0800_4000);
    let mut child = cmd
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|x| {
            if let Some(c) = &cap {
                c.stop();
            }
            format!("ffmpeg gagal jalan ('{}'): {}", e.settings.ffmpeg_path, x)
        })?;

    thread::sleep(Duration::from_millis(900));
    if let Ok(Some(_)) = child.try_wait() {
        if let Some(c) = &cap {
            c.stop();
        }
        let tail = fs::read_to_string(dir.join("ffmpeg.log")).unwrap_or_default();
        return Err(format!("ffmpeg langsung berhenti:\n{}", last_lines(&tail, 6)));
    }

    let flag = Arc::new(AtomicBool::new(false));
    e.stop_flag = flag.clone();
    e.marks.clear();
    e.seg_dir = dir;
    e.child = Some(child);
    if let Some(old) = e.audio.take() {
        old.stop();
    }
    e.audio = cap;
    e.audio_note = note;
    drop(e);

    // pruner: buang segmen lama kalau tidak sedang record
    let sh2 = sh.clone();
    thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_secs(1));
            let e = sh2.lock().unwrap();
            if e.rec_start.is_some() {
                continue;
            }
            let segs = segments(&e.seg_dir);
            let keep = (e.settings.buffer_secs as u64 / SEG_SECS + 4) as usize;
            if segs.len() > keep {
                for i in &segs[..segs.len() - keep] {
                    let _ = fs::remove_file(seg_path(&e.seg_dir, *i));
                }
            }
        }
    });
    Ok(())
}

fn stop_engine(sh: &Shared) {
    let (child, flag, dir, au) = {
        let mut e = sh.lock().unwrap();
        e.rec_start = None;
        e.rec_began = None;
        e.audio_note.clear();
        (e.child.take(), e.stop_flag.clone(), e.seg_dir.clone(), e.audio.take())
    };
    flag.store(true, Ordering::Relaxed);
    if let Some(mut c) = child {
        if let Some(mut si) = c.stdin.take() {
            let _ = si.write_all(b"q");
            let _ = si.flush();
        }
        for _ in 0..30 {
            if let Ok(Some(_)) = c.try_wait() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = c.kill();
        let _ = c.wait();
    }
    // audio dihentikan setelah ffmpeg selesai menutup file
    if let Some(a) = au {
        a.stop();
    }
    if !dir.as_os_str().is_empty() {
        let _ = fs::remove_dir_all(dir);
    }
}

// ───────────────────────── Clip & record ─────────────────────────

/// Gabung segmen jadi mp4 tanpa re-encode (-c copy). Blocking.
fn concat_blocking(
    app: &AppHandle,
    ffmpeg: &str,
    dir: &PathBuf,
    idx: &[u64],
    out_dir: &str,
    prefix: &str,
) -> Option<String> {
    let _ = fs::create_dir_all(out_dir);
    let list = dir.join(format!("list_{}.txt", chrono::Local::now().timestamp_millis()));
    let mut txt = String::new();
    for i in idx {
        txt.push_str(&format!(
            "file '{}'\n",
            seg_path(dir, *i).to_string_lossy().replace('\\', "/")
        ));
    }
    if fs::write(&list, txt).is_err() {
        let _ = app.emit("toast", "Gagal menulis list segmen");
        return None;
    }
    let name = format!("{}_{}.mp4", prefix, chrono::Local::now().format("%Y%m%d_%H%M%S"));
    let out = PathBuf::from(out_dir).join(&name);
    let ok = ff(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy", "-bsf:a", "aac_adtstoasc", "-movflags", "+faststart"])
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let _ = fs::remove_file(&list);
    if ok {
        if let Some(sh) = app.try_state::<Shared>() {
            let offs = marks_to_offsets(&sh.lock().unwrap().marks, idx);
            if !offs.is_empty() {
                let mut m = meta_load(out_dir);
                m.entry(name.clone()).or_default().marks = offs;
                meta_save(out_dir, &m);
            }
        }
        beep(app, 1200, 120);
        let _ = app.emit("toast", format!("Tersimpan: {}", name));
        pop(app, "ok", "Clip tersimpan");
        let max_gb = app
            .try_state::<Shared>()
            .map(|s| s.lock().unwrap().settings.max_gb)
            .unwrap_or(0);
        prune(out_dir, max_gb);
        let _ = app.emit("clips-changed", ());
        Some(name)
    } else {
        let _ = app.emit("toast", "Gagal membuat clip (cek ffmpeg)");
        None
    }
}

fn gather_clip(sh: &Shared, secs: u32) -> Result<(Vec<u64>, String, PathBuf, String), String> {
    let r = {
        let e = sh.lock().unwrap();
        if e.child.is_none() {
            return Err("Buffer belum jalan".into());
        }
        let mut segs = segments(&e.seg_dir);
        segs.pop(); // segmen terakhir masih ditulis
        if segs.is_empty() {
            return Err("Buffer masih kosong, tunggu beberapa detik".into());
        }
        // clip_secs == 0 berarti "simpan seluruh riwayat" (tanpa batas waktu clip, potong sendiri nanti)
        let want = if secs != 0 {
            secs
        } else if e.settings.clip_secs == 0 {
            e.settings.buffer_secs
        } else {
            e.settings.clip_secs
        };
        let want = want.min(e.settings.buffer_secs);
        let n = ((want as u64 + SEG_SECS - 1) / SEG_SECS) as usize;
        let start = segs.len().saturating_sub(n);
        (
            segs[start..].to_vec(),
            e.settings.ffmpeg_path.clone(),
            e.seg_dir.clone(),
            e.settings.out_dir.clone(),
        )
    };
    Ok(r)
}

fn save_clip_impl(app: &AppHandle, sh: &Shared, secs: u32) -> Result<(), String> {
    save_clip_tagged(app, sh, secs, None)
}

fn save_clip_tagged(
    app: &AppHandle,
    sh: &Shared,
    secs: u32,
    tag: Option<String>,
) -> Result<(), String> {
    let after = sh.lock().unwrap().settings.after_secs as u64;
    gather_clip(sh, secs)?; // validasi: buffer jalan & sudah ada isinya
    beep(app, 900, 60);
    if after == 0 {
        let (idx, ffmpeg, dir, out) = gather_clip(sh, secs)?;
        let app2 = app.clone();
        thread::spawn(move || {
            if let Some(n) = concat_blocking(&app2, &ffmpeg, &dir, &idx, &out, "clip") {
                tag_clip(&out, &n, tag.as_deref());
            }
        });
        let _ = app.emit("toast", "Menyimpan clip...");
        return Ok(());
    }
    let (app2, sh2) = (app.clone(), sh.clone());
    let _ = app.emit("toast", format!("Merekam {} detik lagi, lalu disimpan...", after));
    thread::spawn(move || {
        // tunggu momen setelah tombol + satu segmen supaya segmen terakhir selesai ditulis
        thread::sleep(Duration::from_millis(after * 1000 + SEG_SECS * 1000));
        match gather_clip(&sh2, secs) {
            Ok((idx, ffmpeg, dir, out)) => {
                if let Some(n) = concat_blocking(&app2, &ffmpeg, &dir, &idx, &out, "clip") {
                    tag_clip(&out, &n, tag.as_deref());
                }
            }
            Err(e) => {
                let _ = app2.emit("toast", e);
            }
        }
    });
    Ok(())
}

/// true = record dimulai, false = record dihentikan
fn toggle_record_impl(app: &AppHandle, sh: &Shared) -> Result<bool, String> {
    let running = sh.lock().unwrap().child.is_some();
    if !running {
        start_engine(sh)?;
    }
    let mut e = sh.lock().unwrap();
    if e.rec_began.is_none() {
        if e.rec_start.is_some() {
            return Err("Record sebelumnya masih diproses".into());
        }
        let segs = segments(&e.seg_dir);
        let start_val = segs.last().copied().unwrap_or(0);
        e.rec_start = Some(start_val);
        e.rec_began = Some(Instant::now());
        // penanda: kalau WarClip tertutup paksa (crash) selagi record manual, segmen ini
        // dipulihkan otomatis jadi clip saat WarClip dibuka lagi (lihat setup() di main())
        let marker = e.seg_dir.join("RECORDING");
        drop(e);
        let _ = fs::write(&marker, start_val.to_string());
        beep(app, 800, 150);
        let _ = app.emit("toast", "Record dimulai");
        pop(app, "rec", "Merekam dimulai");
        return Ok(true);
    }

    // stop: rec_start tetap diisi sampai concat selesai supaya segmen tidak dipangkas
    e.rec_began = None;
    let start = e.rec_start.unwrap_or(0);
    let ffmpeg = e.settings.ffmpeg_path.clone();
    let dir = e.seg_dir.clone();
    let out = e.settings.out_dir.clone();
    drop(e);

    let app2 = app.clone();
    let sh2 = sh.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(SEG_SECS * 1000 + 600)); // tunggu segmen terakhir selesai
        let mut segs: Vec<u64> = segments(&dir).into_iter().filter(|i| *i >= start).collect();
        segs.pop();
        if !segs.is_empty() {
            concat_blocking(&app2, &ffmpeg, &dir, &segs, &out, "war");
        } else {
            let _ = app2.emit("toast", "Record terlalu pendek");
        }
        let _ = fs::remove_file(dir.join("RECORDING"));
        sh2.lock().unwrap().rec_start = None;
    });
    beep(app, 600, 150);
    let _ = app.emit("toast", "Record dihentikan, menyimpan...");
    pop(app, "rec", "Rekaman dihentikan, menyimpan…");
    Ok(false)
}

/// Ubah index segmen penanda jadi detik dari awal clip (clip = segmen berurutan `idx`).
fn marks_to_offsets(marks: &[u64], idx: &[u64]) -> Vec<f64> {
    let (Some(first), Some(last)) = (idx.first(), idx.last()) else {
        return Vec::new();
    };
    let mut v: Vec<f64> = marks
        .iter()
        .filter(|m| *m >= first && *m <= last)
        .map(|m| (*m - *first) as f64 * SEG_SECS as f64 + SEG_SECS as f64 / 2.0)
        .collect();
    v.dedup();
    v
}

fn add_mark_impl(app: &AppHandle, sh: &Shared) -> Result<(), String> {
    let mut e = sh.lock().unwrap();
    if e.child.is_none() {
        return Err("Aktifkan rekam otomatis dulu, baru bisa menandai momen".into());
    }
    let cur = segments(&e.seg_dir).last().copied().ok_or("Buffer masih kosong")?;
    if e.marks.last() != Some(&cur) {
        e.marks.push(cur);
        if e.marks.len() > 500 {
            e.marks.remove(0);
        }
    }
    drop(e);
    beep(app, 1500, 50);
    let _ = app.emit("toast", "Momen ditandai");
    pop(app, "mark", "Momen ditandai");
    Ok(())
}

// ───────────────────────── Hotkeys ─────────────────────────

fn register_hotkeys(app: &AppHandle, st: &Settings) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let a = app.clone();
    gs.on_shortcut(st.hotkey_clip.as_str(), move |_app, _sc, ev| {
        if ev.state() == ShortcutState::Pressed {
            let sh = a.state::<Shared>().inner().clone();
            if let Err(e) = save_clip_impl(&a, &sh, 0) {
                let _ = a.emit("toast", e);
            }
        }
    })
    .map_err(|e| format!("Hotkey clip '{}': {}", st.hotkey_clip, e))?;

    let a = app.clone();
    gs.on_shortcut(st.hotkey_record.as_str(), move |_app, _sc, ev| {
        if ev.state() == ShortcutState::Pressed {
            let sh = a.state::<Shared>().inner().clone();
            if let Err(e) = toggle_record_impl(&a, &sh) {
                let _ = a.emit("toast", e);
            }
        }
    })
    .map_err(|e| format!("Hotkey record '{}': {}", st.hotkey_record, e))?;

    if !st.hotkey_mark.is_empty() {
        let a = app.clone();
        gs.on_shortcut(st.hotkey_mark.as_str(), move |_app, _sc, ev| {
            if ev.state() == ShortcutState::Pressed {
                let sh = a.state::<Shared>().inner().clone();
                if let Err(e) = add_mark_impl(&a, &sh) {
                    let _ = a.emit("toast", e);
                }
            }
        })
        .map_err(|e| format!("Hotkey penanda '{}': {}", st.hotkey_mark, e))?;
    }
    Ok(())
}

// ───────────────────────── Commands ─────────────────────────

#[derive(Serialize)]
struct Status {
    buffering: bool,
    recording: bool,
    rec_secs: u64,
    segments: usize,
    error: Option<String>,
    audio_note: String,
}

#[derive(Serialize)]
struct Clip {
    name: String,
    path: String,
    size_mb: f64,
    modified: u64,
    fav: bool,
    tags: Vec<String>,
    marks: Vec<f64>,
}

#[tauri::command]
fn get_settings(sh: State<'_, Shared>) -> Settings {
    sh.lock().unwrap().settings.clone()
}

#[tauri::command]
fn save_settings(app: AppHandle, sh: State<'_, Shared>, mut settings: Settings) -> Result<(), String> {
    finalize(&mut settings);
    {
        let mut e = sh.lock().unwrap();
        let json = serde_json::to_string_pretty(&settings).map_err(|x| x.to_string())?;
        fs::write(&e.config_path, json).map_err(|x| x.to_string())?;
        e.settings = settings.clone();
    }
    POPUP_ON.store(settings.popup, Ordering::Relaxed);
    register_hotkeys(&app, &settings)
}

#[tauri::command]
async fn start_buffer(sh: State<'_, Shared>) -> Result<(), String> {
    start_engine(sh.inner())
}

#[tauri::command]
fn stop_buffer(sh: State<'_, Shared>) -> Result<(), String> {
    {
        let e = sh.lock().unwrap();
        if e.rec_start.is_some() {
            return Err("Hentikan record dulu".into());
        }
    }
    stop_engine(sh.inner());
    Ok(())
}

#[tauri::command]
fn save_clip(app: AppHandle, sh: State<'_, Shared>, secs: u32) -> Result<(), String> {
    save_clip_impl(&app, sh.inner(), secs)
}

#[tauri::command]
async fn toggle_record(app: AppHandle, sh: State<'_, Shared>) -> Result<bool, String> {
    toggle_record_impl(&app, sh.inner())
}

#[tauri::command]
fn status(sh: State<'_, Shared>) -> Status {
    let mut e = sh.lock().unwrap();
    let exited = match e.child.as_mut() {
        Some(c) => !matches!(c.try_wait(), Ok(None)),
        None => false,
    };
    let mut error = None;
    if exited {
        let tail = fs::read_to_string(e.seg_dir.join("ffmpeg.log")).unwrap_or_default();
        error = Some(format!("ffmpeg berhenti:\n{}", last_lines(&tail, 6)));
        e.stop_flag.store(true, Ordering::Relaxed);
        e.child = None;
        e.rec_began = None;
        e.rec_start = None;
        if let Some(a) = e.audio.take() {
            a.stop();
        }
    }
    Status {
        audio_note: e.audio_note.clone(),
        buffering: e.child.is_some(),
        recording: e.rec_began.is_some(),
        rec_secs: e.rec_began.map(|t| t.elapsed().as_secs()).unwrap_or(0),
        segments: if e.child.is_some() { segments(&e.seg_dir).len() } else { 0 },
        error,
    }
}

#[tauri::command]
fn list_clips(sh: State<'_, Shared>) -> Vec<Clip> {
    let dir = sh.lock().unwrap().settings.out_dir.clone();
    let meta = meta_load(&dir);
    let mut v: Vec<Clip> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().map(|x| x == "mp4").unwrap_or(false))
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    let name = e.file_name().to_string_lossy().to_string();
                    let mt = meta.get(&name).cloned().unwrap_or_default();
                    Some(Clip {
                        fav: mt.fav,
                        tags: mt.tags,
                        marks: mt.marks,
                        name,
                        path: e.path().to_string_lossy().to_string(),
                        size_mb: m.len() as f64 / 1_048_576.0,
                        modified: m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    v
}

#[tauri::command]
fn reveal(path: String) {
    let _ = Command::new("explorer").arg(format!("/select,{}", path)).spawn();
}

// ───────────────────────── Clip manager: tag, favorit, hapus, trim, clipboard ─────────────────────────

#[derive(Serialize, Deserialize, Default, Clone)]
struct Meta {
    fav: bool,
    tags: Vec<String>,
    /// penanda momen (detik dari awal clip)
    #[serde(default)]
    marks: Vec<f64>,
}

type MetaMap = std::collections::HashMap<String, Meta>;

fn meta_path(out: &str) -> PathBuf {
    PathBuf::from(out).join("clips_meta.json")
}

fn meta_load(out: &str) -> MetaMap {
    fs::read_to_string(meta_path(out))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn meta_save(out: &str, m: &MetaMap) {
    if let Ok(j) = serde_json::to_string_pretty(m) {
        let _ = fs::write(meta_path(out), j);
    }
}

fn tag_clip(out: &str, name: &str, tag: Option<&str>) {
    if let Some(t) = tag {
        let mut m = meta_load(out);
        let e = m.entry(name.to_string()).or_default();
        if !e.tags.iter().any(|x| x == t) {
            e.tags.push(t.to_string());
        }
        meta_save(out, &m);
    }
}

/// Nama file dari UI harus nama polos .mp4 (tanpa path) supaya aman.
fn safe_name(name: &str) -> bool {
    !name.contains('/') && !name.contains('\\') && !name.contains("..") && name.ends_with(".mp4")
}

/// Hapus clip terlama (kecuali favorit) sampai ukuran folder di bawah batas.
fn prune(out: &str, max_gb: u32) {
    if max_gb == 0 {
        return;
    }
    let limit = max_gb as u64 * 1_073_741_824;
    let mut files: Vec<(PathBuf, u64, u64, String)> = fs::read_dir(out)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().map(|x| x == "mp4").unwrap_or(false))
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
                    Some((e.path(), m.len(), t, e.file_name().to_string_lossy().to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= limit {
        return;
    }
    files.sort_by_key(|f| f.2);
    let mut meta = meta_load(out);
    let mut changed = false;
    for (p, sz, _, name) in files {
        if total <= limit {
            break;
        }
        if meta.get(&name).map(|m| m.fav).unwrap_or(false) {
            continue;
        }
        if fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(sz);
            meta.remove(&name);
            changed = true;
        }
    }
    if changed {
        meta_save(out, &meta);
    }
}

/// Salin FILE ke clipboard Windows (bisa langsung di-paste ke Discord/WhatsApp).
fn clipboard_file(p: &PathBuf) -> bool {
    let q = p.to_string_lossy().replace('\'', "''");
    ff("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("Set-Clipboard -LiteralPath '{}'", q))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[tauri::command]
fn set_meta(sh: State<'_, Shared>, name: String, fav: bool, tags: Vec<String>) -> Result<(), String> {
    if !safe_name(&name) {
        return Err("Nama file tidak valid".into());
    }
    let out = sh.lock().unwrap().settings.out_dir.clone();
    let mut m = meta_load(&out);
    let marks = m.get(&name).map(|x| x.marks.clone()).unwrap_or_default();
    m.insert(name, Meta { fav, tags, marks });
    meta_save(&out, &m);
    Ok(())
}

#[tauri::command]
fn delete_clip(app: AppHandle, sh: State<'_, Shared>, name: String) -> Result<(), String> {
    if !safe_name(&name) {
        return Err("Nama file tidak valid".into());
    }
    let out = sh.lock().unwrap().settings.out_dir.clone();
    fs::remove_file(PathBuf::from(&out).join(&name)).map_err(|e| e.to_string())?;
    let mut m = meta_load(&out);
    if m.remove(&name).is_some() {
        meta_save(&out, &m);
    }
    let _ = app.emit("clips-changed", ());
    Ok(())
}

/// Hapus beberapa clip sekaligus. Mengembalikan jumlah yang berhasil dihapus.
#[tauri::command]
fn delete_clips(app: AppHandle, sh: State<'_, Shared>, names: Vec<String>) -> Result<usize, String> {
    let out = sh.lock().unwrap().settings.out_dir.clone();
    let mut m = meta_load(&out);
    let mut ok = 0usize;
    let mut last_err = String::new();
    for name in &names {
        if !safe_name(name) {
            continue;
        }
        match fs::remove_file(PathBuf::from(&out).join(name)) {
            Ok(()) => {
                ok += 1;
                m.remove(name);
            }
            Err(e) => last_err = format!("{}: {}", name, e),
        }
    }
    meta_save(&out, &m);
    let _ = app.emit("clips-changed", ());
    if ok == 0 && !last_err.is_empty() {
        return Err(last_err);
    }
    Ok(ok)
}

/// Potong clip tanpa re-encode (instan). Awal bisa mundur sampai ±2 detik ke keyframe terdekat.
/// Nama baru dari pengguna -> nama file .mp4 yang aman.
fn clean_clip_name(n: &str) -> Result<String, String> {
    let t = n.trim().trim_end_matches(".mp4").trim_end_matches(".MP4").trim();
    if t.is_empty() {
        return Err("Nama tidak boleh kosong".into());
    }
    if t.chars().count() > 100 {
        return Err("Nama terlalu panjang (maks 100 karakter)".into());
    }
    if t.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)) || t.ends_with('.') {
        return Err("Nama mengandung karakter yang tidak boleh dipakai di nama file".into());
    }
    Ok(format!("{}.mp4", t))
}

#[tauri::command]
fn rename_clip(app: AppHandle, sh: State<'_, Shared>, name: String, new_name: String) -> Result<String, String> {
    if !safe_name(&name) {
        return Err("Nama file tidak valid".into());
    }
    let new = clean_clip_name(&new_name)?;
    if new == name {
        return Ok(new);
    }
    let out = sh.lock().unwrap().settings.out_dir.clone();
    let (from, to) = (PathBuf::from(&out).join(&name), PathBuf::from(&out).join(&new));
    if to.exists() {
        return Err("Sudah ada clip dengan nama itu".into());
    }
    fs::rename(&from, &to).map_err(|e| format!("Gagal ganti nama: {}", e))?;
    let mut m = meta_load(&out);
    if let Some(x) = m.remove(&name) {
        m.insert(new.clone(), x);
        meta_save(&out, &m);
    }
    let _ = app.emit("clips-changed", ());
    Ok(new)
}

/// Filter ffmpeg untuk 1080x1920. "fit": seluruh video di tengah, latar blur. "crop": zoom ke tengah.
fn vertical_filter(mode: &str) -> Result<&'static str, String> {
    match mode {
        "fit" => Ok("[0:v]split=2[a][b];[b]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=30:3[bg];[a]scale=1080:-2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,format=yuv420p[v]"),
        "crop" => Ok("[0:v]scale=-2:1920,crop=1080:1920,format=yuv420p[v]"),
        _ => Err("Mode ekspor tidak dikenal".into()),
    }
}

/// Ekspor clip ke 9:16 (TikTok / Shorts / Reels). Hasil jadi clip baru.
#[tauri::command]
async fn export_vertical(app: AppHandle, sh: State<'_, Shared>, name: String, mode: String) -> Result<String, String> {
    if !safe_name(&name) {
        return Err("Nama file tidak valid".into());
    }
    let filter = vertical_filter(&mode)?;
    let (ffmpeg, enc, out) = {
        let e = sh.lock().unwrap();
        (e.settings.ffmpeg_path.clone(), e.settings.encoder.clone(), e.settings.out_dir.clone())
    };
    let src = PathBuf::from(&out).join(&name);
    if !src.exists() {
        return Err("Clip tidak ditemukan".into());
    }
    let stem = name.trim_end_matches(".mp4");
    let mut new = format!("{}_9x16.mp4", stem);
    if PathBuf::from(&out).join(&new).exists() {
        new = format!("{}_9x16_{}.mp4", stem, chrono::Local::now().format("%H%M%S"));
    }
    let dst = PathBuf::from(&out).join(&new);
    let mut c = ff(&ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(&src);
    c.args(["-filter_complex", filter, "-map", "[v]", "-map", "0:a?"]);
    if enc == "h264_nvenc" {
        c.args(["-c:v", "h264_nvenc", "-preset", "p4", "-b:v", "10M"]);
    } else {
        c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "21"]);
    }
    c.args(["-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"]).arg(&dst);
    let ok = c.stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if !ok || !dst.exists() {
        let _ = fs::remove_file(&dst);
        return Err("Gagal ekspor 9:16 (cek ffmpeg)".into());
    }
    let mut m = meta_load(&out);
    let mut tags = m.get(&name).map(|x| x.tags.clone()).unwrap_or_default();
    if !tags.iter().any(|t| t == "vertikal") {
        tags.push("vertikal".into());
    }
    m.insert(new.clone(), Meta { fav: false, tags, marks: Vec::new() });
    meta_save(&out, &m);
    let _ = app.emit("clips-changed", ());
    Ok(new)
}

#[tauri::command]
fn mark_moment(app: AppHandle, sh: State<'_, Shared>) -> Result<(), String> {
    add_mark_impl(&app, sh.inner())
}

#[tauri::command]
async fn trim_clip(
    app: AppHandle,
    sh: State<'_, Shared>,
    name: String,
    start: f64,
    end: f64,
) -> Result<String, String> {
    if !safe_name(&name) || start < 0.0 || end <= start + 0.5 {
        return Err("Rentang potong tidak valid".into());
    }
    let (ffmpeg, out) = {
        let e = sh.lock().unwrap();
        (e.settings.ffmpeg_path.clone(), e.settings.out_dir.clone())
    };
    let src = PathBuf::from(&out).join(&name);
    let new = format!(
        "{}_trim_{}.mp4",
        name.trim_end_matches(".mp4"),
        chrono::Local::now().format("%H%M%S")
    );
    let dst = PathBuf::from(&out).join(&new);
    let ok = ff(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss"])
        .arg(format!("{:.3}", start))
        .arg("-t")
        .arg(format!("{:.3}", end - start))
        .arg("-i")
        .arg(&src)
        .args(["-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"])
        .arg(&dst)
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return Err("Gagal memotong clip".into());
    }
    let mut m = meta_load(&out);
    if let Some(x) = m.get(&name).cloned() {
        m.insert(new.clone(), Meta { fav: false, tags: x.tags, marks: Vec::new() });
        meta_save(&out, &m);
    }
    let _ = app.emit("clips-changed", ());
    Ok(new)
}

/// Potong satu atau beberapa bagian dari rekaman panjang (tanpa re-encode).
/// join=false: tiap bagian jadi clip sendiri. join=true: semua bagian digabung jadi satu video.
#[tauri::command]
async fn cut_segments(
    app: AppHandle,
    sh: State<'_, Shared>,
    name: String,
    segments: Vec<(f64, f64)>,
    join: bool,
) -> Result<Vec<String>, String> {
    if !safe_name(&name) {
        return Err("Nama file tidak valid".into());
    }
    if segments.is_empty() || segments.len() > 40 {
        return Err("Pilih 1-40 bagian".into());
    }
    if segments.iter().any(|(a, b)| *a < 0.0 || *b <= *a + 0.5) {
        return Err("Ada rentang potong yang tidak valid".into());
    }
    let (ffmpeg, out) = {
        let e = sh.lock().unwrap();
        (e.settings.ffmpeg_path.clone(), e.settings.out_dir.clone())
    };
    let src = PathBuf::from(&out).join(&name);
    if !src.exists() {
        return Err("File sumber tidak ditemukan".into());
    }
    let base = name.trim_end_matches(".mp4").to_string();
    let stamp = chrono::Local::now().format("%H%M%S").to_string();
    let tmp = std::env::temp_dir();

    let cut = |a: f64, b: f64, dst: &PathBuf| -> bool {
        ff(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-ss"])
            .arg(format!("{:.3}", a))
            .arg("-t")
            .arg(format!("{:.3}", b - a))
            .arg("-i")
            .arg(&src)
            .args(["-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"])
            .arg(dst)
            .stdin(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };

    let mut made: Vec<String> = Vec::new();
    if !join {
        for (i, (a, b)) in segments.iter().enumerate() {
            let nm = format!("{}_bagian{}_{}.mp4", base, i + 1, stamp);
            if !cut(*a, *b, &PathBuf::from(&out).join(&nm)) {
                return Err(format!("Gagal memotong bagian {}", i + 1));
            }
            made.push(nm);
        }
    } else {
        let mut parts: Vec<PathBuf> = Vec::new();
        for (i, (a, b)) in segments.iter().enumerate() {
            let p = tmp.join(format!("warclip_part_{}_{}.mp4", stamp, i));
            if !cut(*a, *b, &p) {
                for x in &parts {
                    let _ = fs::remove_file(x);
                }
                return Err(format!("Gagal memotong bagian {}", i + 1));
            }
            parts.push(p);
        }
        let list = tmp.join(format!("warclip_join_{}.txt", stamp));
        let txt: String = parts
            .iter()
            .map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\\', "/")))
            .collect();
        fs::write(&list, txt).map_err(|e| e.to_string())?;
        let nm = format!("{}_gabung_{}.mp4", base, stamp);
        let dst = PathBuf::from(&out).join(&nm);
        let ok = ff(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
            .arg(&list)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&dst)
            .stdin(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let _ = fs::remove_file(&list);
        for x in &parts {
            let _ = fs::remove_file(x);
        }
        if !ok {
            return Err("Gagal menggabungkan bagian".into());
        }
        made.push(nm);
    }

    let mut m = meta_load(&out);
    let tags = m.get(&name).map(|x| x.tags.clone()).unwrap_or_default();
    for n in &made {
        m.insert(n.clone(), Meta { fav: false, tags: tags.clone(), marks: Vec::new() });
    }
    meta_save(&out, &m);
    let _ = app.emit("clips-changed", ());
    Ok(made)
}

#[tauri::command]
async fn copy_clip(sh: State<'_, Shared>, name: String) -> Result<(), String> {
    if !safe_name(&name) {
        return Err("Nama file tidak valid".into());
    }
    let out = sh.lock().unwrap().settings.out_dir.clone();
    if clipboard_file(&PathBuf::from(out).join(name)) {
        Ok(())
    } else {
        Err("Gagal menyalin ke clipboard".into())
    }
}

/// Buat versi kecil (mis. 10 MB untuk Discord) lalu salin ke clipboard.
#[tauri::command]
async fn copy_small(
    app: AppHandle,
    sh: State<'_, Shared>,
    name: String,
    target_mb: u32,
) -> Result<String, String> {
    if !safe_name(&name) || target_mb == 0 {
        return Err("Parameter tidak valid".into());
    }
    let (ffmpeg, out, enc) = {
        let e = sh.lock().unwrap();
        (
            e.settings.ffmpeg_path.clone(),
            e.settings.out_dir.clone(),
            e.settings.encoder.clone(),
        )
    };
    let src = PathBuf::from(&out).join(&name);
    let size = fs::metadata(&src).map_err(|e| e.to_string())?.len();
    if size <= target_mb as u64 * 1_048_576 {
        // sudah cukup kecil: salin aslinya
        return if clipboard_file(&src) { Ok(name) } else { Err("Gagal menyalin ke clipboard".into()) };
    }

    let info = ff(&ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(&src)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&info.stderr).to_string();
    let dur = text
        .split("Duration: ")
        .nth(1)
        .and_then(|r| {
            let t = r.split(',').next()?;
            let p: Vec<f64> = t.trim().split(':').filter_map(|x| x.parse().ok()).collect();
            if p.len() == 3 {
                Some(p[0] * 3600.0 + p[1] * 60.0 + p[2])
            } else {
                None
            }
        })
        .ok_or("Gagal membaca durasi clip")?;

    let total_kbps = (target_mb as f64 * 8192.0 * 0.92 / dur.max(1.0)) as i64;
    let v = (total_kbps - 96).max(250) as u32;
    let dst_name = format!("{}_{}mb.mp4", name.trim_end_matches(".mp4"), target_mb);
    let dst = PathBuf::from(&out).join(&dst_name);

    let mut c = ff(&ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(&src);
    if v < 3000 {
        c.args(["-vf", "scale=-2:720"]);
    }
    if enc == "h264_nvenc" {
        c.args(["-c:v", "h264_nvenc", "-preset", "p4"]);
    } else {
        c.args(["-c:v", "libx264", "-preset", "veryfast"]);
    }
    c.arg("-b:v").arg(format!("{}k", v));
    c.arg("-maxrate").arg(format!("{}k", v));
    c.arg("-bufsize").arg(format!("{}k", v * 2));
    c.args(["-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart"]).arg(&dst);
    let ok = c
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return Err("Gagal membuat versi kecil".into());
    }
    let _ = app.emit("clips-changed", ());
    if clipboard_file(&dst) {
        Ok(dst_name)
    } else {
        Err("Versi kecil jadi, tapi gagal menyalin ke clipboard".into())
    }
}

// ───────────────────────── Kirim ke Discord (webhook + thread) ─────────────────────────

#[derive(Clone, Serialize)]
struct SendEvt {
    name: String,
    state: String,
    msg: String,
}

fn evt(app: &AppHandle, name: &str, state: &str, msg: &str) {
    let _ = app.emit(
        "send-progress",
        SendEvt { name: name.to_string(), state: state.to_string(), msg: msg.to_string() },
    );
}

fn check_hook(h: &str) -> Result<(), String> {
    let h = h.trim();
    if h.starts_with("https://discord.com/api/webhooks/")
        || h.starts_with("https://discordapp.com/api/webhooks/")
    {
        Ok(())
    } else {
        Err("Webhook Discord belum diisi atau formatnya salah (Pengaturan)".into())
    }
}

/// Terima ID polos atau link "Copy Link" thread: https://discord.com/channels/GUILD/THREAD[/MSG]
fn parse_thread_id(s: &str) -> Result<Option<String>, String> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let id = if t.chars().all(|c| c.is_ascii_digit()) {
        t.to_string()
    } else {
        let after = t
            .split("/channels/")
            .nth(1)
            .ok_or("Link thread tidak valid. Pakai Copy Link dari thread di Discord.")?;
        after
            .split(|c: char| c == '/' || c == '?' || c == '#')
            .nth(1)
            .unwrap_or("")
            .to_string()
    };
    if id.len() < 15 || id.len() > 21 || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("ID thread tidak valid".into());
    }
    Ok(Some(id))
}

/// POST ke webhook lewat curl.exe (bawaan Windows 10/11), tanpa dependensi tambahan.
fn clean_name(n: &str) -> Result<String, String> {
    let t: String = n.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
    if t.is_empty() {
        return Err("Isi dulu nama kamu di Pengaturan → Discord (Nama pengirim)".into());
    }
    let low = t.to_lowercase();
    if low.contains("discord") || low.contains("clyde") || low == "everyone" || low == "here" {
        return Err("Nama pengirim tidak boleh memuat \"discord\" atau \"clyde\"".into());
    }
    if t.chars().count() > 80 {
        return Err("Nama pengirim maksimal 80 karakter".into());
    }
    Ok(t)
}

fn post_webhook(
    hook: &str,
    thread: Option<&str>,
    file: Option<&PathBuf>,
    content: &str,
    username: &str,
) -> Result<(), String> {
    let mut url = hook.trim().to_string();
    url.push_str(if url.contains('?') { "&" } else { "?" });
    url.push_str("wait=true");
    if let Some(t) = thread {
        url.push_str("&thread_id=");
        url.push_str(t);
    }
    let payload = serde_json::json!({
        "content": content,
        "username": username,
        "allowed_mentions": { "parse": [] }
    })
    .to_string();
    let resp = std::env::temp_dir().join(format!(
        "warclip_resp_{}.json",
        chrono::Local::now().timestamp_millis()
    ));

    let mut c = ff("curl.exe");
    c.args(["-sS", "--max-time", "900", "-o"])
        .arg(&resp)
        .args(["-w", "%{http_code}"])
        .arg("--form-string")
        .arg(format!("payload_json={}", payload));
    if let Some(f) = file {
        c.arg("-F").arg(format!("files[0]=@\"{}\"", f.to_string_lossy()));
    }
    c.arg(&url).stdin(Stdio::null());
    let out = c.output().map_err(|e| format!("curl.exe gagal jalan: {}", e))?;
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let body = fs::read_to_string(&resp).unwrap_or_default();
    let _ = fs::remove_file(&resp);

    if code == "200" || code == "204" {
        return Ok(());
    }
    let msg = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| String::from_utf8_lossy(&out.stderr).trim().to_string());
    Err(format!("Discord {}: {}", if code.is_empty() { "?" } else { &code }, msg))
}

/// Kompres ke ≤ target_mb (bitrate dihitung dari durasi). Menolak kalau kualitasnya tidak layak.
fn compress_clip(
    ffmpeg: &str,
    enc: &str,
    src: &PathBuf,
    dst: &PathBuf,
    target_mb: u32,
) -> Result<(), String> {
    let info = ff(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(src)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&info.stderr).to_string();
    let dur = text
        .split("Duration: ")
        .nth(1)
        .and_then(|r| {
            let t = r.split(',').next()?;
            let p: Vec<f64> = t.trim().split(':').filter_map(|x| x.parse().ok()).collect();
            if p.len() == 3 {
                Some(p[0] * 3600.0 + p[1] * 60.0 + p[2])
            } else {
                None
            }
        })
        .ok_or("Gagal membaca durasi clip")?;

    let total_kbps = (target_mb as f64 * 8192.0 * 0.90 / dur.max(1.0)) as i64;
    let v = (total_kbps - 96).max(0) as u32;
    if v < 250 {
        return Err(format!(
            "Terlalu panjang ({:.0} dtk) untuk dikompres ke {} MB tanpa merusak kualitas. Potong dulu atau naikkan batas upload.",
            dur, target_mb
        ));
    }
    let mut c = ff(ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(src);
    if v < 700 {
        c.args(["-vf", "scale=-2:480"]);
    } else if v < 3000 {
        c.args(["-vf", "scale=-2:720"]);
    }
    if enc == "h264_nvenc" {
        c.args(["-c:v", "h264_nvenc", "-preset", "p4"]);
    } else {
        c.args(["-c:v", "libx264", "-preset", "veryfast"]);
    }
    c.arg("-b:v").arg(format!("{}k", v));
    c.arg("-maxrate").arg(format!("{}k", v));
    c.arg("-bufsize").arg(format!("{}k", v * 2));
    c.args(["-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart"]).arg(dst);
    let ok = c.stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if !ok || !dst.exists() {
        return Err("Gagal mengompres video".into());
    }
    let size = fs::metadata(dst).map(|m| m.len()).unwrap_or(u64::MAX);
    if size > target_mb as u64 * 1_048_576 {
        return Err("Hasil kompres masih melebihi batas upload".into());
    }
    Ok(())
}

/// Kirim clip terpilih ke thread Discord. Clip yang melebihi batas dikompres otomatis.
#[tauri::command]
async fn send_discord(
    app: AppHandle,
    sh: State<'_, Shared>,
    names: Vec<String>,
    thread: String,
    message: String,
) -> Result<(), String> {
    let (ffmpeg, out, enc, hook, limit, who) = {
        let e = sh.lock().unwrap();
        (
            e.settings.ffmpeg_path.clone(),
            e.settings.out_dir.clone(),
            e.settings.encoder.clone(),
            e.settings.discord_webhook.clone(),
            e.settings.discord_mb.max(1),
            e.settings.player_name.clone(),
        )
    };
    check_hook(&hook)?;
    let who = clean_name(&who)?;
    let tid = parse_thread_id(&thread)?;
    let limit_bytes = limit as u64 * 1_048_576 * 98 / 100;

    for (i, name) in names.iter().enumerate() {
        if !safe_name(name) {
            evt(&app, name, "error", "Nama file tidak valid");
            continue;
        }
        let src = PathBuf::from(&out).join(name);
        let size = match fs::metadata(&src) {
            Ok(m) => m.len(),
            Err(e) => {
                evt(&app, name, "error", &e.to_string());
                continue;
            }
        };
        let mut file = src.clone();
        if size > limit_bytes {
            evt(&app, name, "compress", &format!("Mengompres ke ≤ {} MB…", limit));
            let dst = PathBuf::from(&out).join(format!(
                "{}_dc{}mb.mp4",
                name.trim_end_matches(".mp4"),
                limit
            ));
            let reuse = fs::metadata(&dst).map(|m| m.len() <= limit_bytes).unwrap_or(false);
            if !reuse {
                if let Err(e) = compress_clip(&ffmpeg, &enc, &src, &dst, limit) {
                    evt(&app, name, "error", &e);
                    continue;
                }
            }
            file = dst;
        }
        evt(&app, name, "upload", "Mengirim…");
        let content = if i == 0 { message.clone() } else { String::new() };
        match post_webhook(&hook, tid.as_deref(), Some(&file), &content, &who) {
            Ok(()) => {
                tag_clip(&out, name, Some("terkirim"));
                evt(&app, name, "done", "");
            }
            Err(e) => evt(&app, name, "error", &e),
        }
    }
    let _ = app.emit("clips-changed", ());
    Ok(())
}

/// Kirim pesan uji (tanpa file) ke thread untuk mengecek webhook dan thread.
#[tauri::command]
async fn discord_test(sh: State<'_, Shared>, thread: String) -> Result<(), String> {
    let (hook, who) = {
        let e = sh.lock().unwrap();
        (e.settings.discord_webhook.clone(), e.settings.player_name.clone())
    };
    check_hook(&hook)?;
    let who = clean_name(&who)?;
    let tid = parse_thread_id(&thread)?;
    post_webhook(&hook, tid.as_deref(), None, "✅ WarClip terhubung (pesan tes)", &who)
}


// ───────────────────────── Relay (daftar thread dari hosting) ─────────────────────────

fn relay_url(base: &str, action: &str) -> Result<String, String> {
    let b = base.trim();
    if !(b.starts_with("https://") || b.starts_with("http://localhost") || b.starts_with("http://127.0.0.1")) {
        return Err("URL relay harus diawali https:// (Pengaturan → Discord)".into());
    }
    // folder tanpa "/" di akhir bikin server redirect (301) dan curl tidak mengikutinya
    let b = if !b.contains('?') && !b.ends_with('/') && !b.ends_with(".php") {
        format!("{}/", b)
    } else {
        b.to_string()
    };
    Ok(format!("{}{}a={}", b, if b.contains('?') { "&" } else { "?" }, action))
}

fn relay_call(base: &str, key: &str, action: &str, body: Option<String>) -> Result<serde_json::Value, String> {
    if key.trim().is_empty() {
        return Err("Kunci relay belum diisi (Pengaturan → Discord)".into());
    }
    let url = relay_url(base, action)?;
    let stamp = chrono::Local::now().timestamp_millis();
    let tmp = std::env::temp_dir();
    let hdr = tmp.join(format!("warclip_h_{}.txt", stamp));
    let resp = tmp.join(format!("warclip_r_{}.json", stamp));
    let bodyf = tmp.join(format!("warclip_b_{}.json", stamp));
    // kunci lewat file header supaya tidak tampil di daftar proses
    fs::write(&hdr, format!("X-WarClip-Key: {}\r\nContent-Type: application/json\r\n", key.trim()))
        .map_err(|e| e.to_string())?;
    let mut c = ff("curl.exe");
    c.args(["-sS", "--max-time", "30", "-o"]).arg(&resp).args(["-w", "%{http_code}", "-H"]);
    c.arg(format!("@{}", hdr.to_string_lossy()));
    if let Some(b) = &body {
        fs::write(&bodyf, b).map_err(|e| e.to_string())?;
        c.args(["-X", "POST", "--data-binary"]).arg(format!("@{}", bodyf.to_string_lossy()));
    }
    c.arg(&url).stdin(Stdio::null());
    let out = c.output();
    let text = fs::read_to_string(&resp).unwrap_or_default();
    let _ = fs::remove_file(&hdr);
    let _ = fs::remove_file(&resp);
    let _ = fs::remove_file(&bodyf);
    let out = out.map_err(|e| format!("curl.exe gagal jalan: {}", e))?;
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if code != "200" {
        let m = json.get("error").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| {
            let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if e.is_empty() { format!("HTTP {}", if code.is_empty() { "?" } else { &code }) } else { e }
        });
        return Err(format!("Relay: {}", m));
    }
    Ok(json)
}

#[derive(Serialize, Clone)]
struct ThreadItem {
    id: String,
    name: String,
}

#[tauri::command]
async fn list_threads(sh: State<'_, Shared>) -> Result<Vec<ThreadItem>, String> {
    let (u, k) = {
        let e = sh.lock().unwrap();
        (e.settings.relay_url.clone(), e.settings.relay_key.clone())
    };
    let j = relay_call(&u, &k, "list", None)?;
    let arr = j.get("threads").and_then(|v| v.as_array()).ok_or("Balasan relay tidak dikenal")?;
    Ok(arr
        .iter()
        .filter_map(|t| {
            Some(ThreadItem {
                id: t.get("id")?.as_str()?.to_string(),
                name: t.get("name")?.as_str()?.to_string(),
            })
        })
        .collect())
}

#[tauri::command]
async fn create_thread(sh: State<'_, Shared>, name: String) -> Result<ThreadItem, String> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("Nama thread 1-100 karakter".into());
    }
    let (u, k) = {
        let e = sh.lock().unwrap();
        (e.settings.relay_url.clone(), e.settings.relay_key.clone())
    };
    let j = relay_call(&u, &k, "create", Some(serde_json::json!({ "name": name }).to_string()))?;
    Ok(ThreadItem {
        id: j.get("id").and_then(|v| v.as_str()).ok_or("Balasan relay tidak dikenal")?.to_string(),
        name: j.get("name").and_then(|v| v.as_str()).unwrap_or(&name).to_string(),
    })
}

// ───────────────────────── Cek update ─────────────────────────

/// File JSON statis di hosting sendiri (sama tempat relay Discord). Format:
/// {"version":"1.2.0","notes":"Catatan singkat","url":"https://.../download"}
const RELEASE_API: &str = "https://api.github.com/repos/aftlah/warclip/releases/latest";
const INSTALLER_URL: &str = "https://github.com/aftlah/warclip/releases/latest/download/WarClip-Setup.exe";
const DOWNLOAD_PAGE: &str = "https://aftlah.my.id/warclip/download/";

#[derive(Serialize, Deserialize, Default)]
struct UpdateInfo {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    url: String,
}

fn parse_ver(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

fn is_newer(remote: &str, current: &str) -> bool {
    let r = parse_ver(remote);
    let c = parse_ver(current);
    for i in 0..r.len().max(c.len()) {
        let rv = r.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if rv != cv {
            return rv > cv;
        }
    }
    false
}

/// Cek versi terbaru dari rilis GitHub. None = sudah versi terbaru / tidak ada info.
#[tauri::command]
async fn check_update() -> Result<Option<UpdateInfo>, String> {
    let resp = std::env::temp_dir().join(format!(
        "warclip_upd_{}.json",
        chrono::Local::now().timestamp_millis()
    ));
    let ok = ff("curl.exe")
        .args(["-sS", "--max-time", "10", "-H", "User-Agent: WarClip", "-o"])
        .arg(&resp)
        .arg(RELEASE_API)
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let text = fs::read_to_string(&resp).unwrap_or_default();
    let _ = fs::remove_file(&resp);
    if !ok || text.trim().is_empty() {
        return Err("Gagal cek update".into());
    }
    let j: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "Balasan rilis tidak dikenal".to_string())?;
    let tag = j.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").trim().trim_start_matches('v').to_string();
    if tag.is_empty() {
        return Err("Balasan rilis tidak dikenal".into());
    }
    if is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        Ok(Some(UpdateInfo {
            version: tag,
            notes: j.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            url: DOWNLOAD_PAGE.to_string(),
        }))
    } else {
        Ok(None)
    }
}

/// Unduh installer terbaru dari rilis GitHub lalu jalankan: pemasangan berjalan sendiri
/// (progress kecil), app lama ditutup, dan app baru terbuka lagi setelah selesai.
/// URL installer sengaja tertanam di sini (bukan dibaca dari server) supaya hanya file
/// dari rilis GitHub proyek ini yang pernah dijalankan.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    use std::io::Read as _;
    let path = std::env::temp_dir().join("WarClip-Update.exe");
    let _ = fs::remove_file(&path);
    let ok = ff("curl.exe")
        .args(["-sSL", "--fail", "--max-time", "900", "-o"])
        .arg(&path)
        .arg(INSTALLER_URL)
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = fs::remove_file(&path);
        return Err("Gagal mengunduh update. Cek koneksi internet.".into());
    }
    let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let mut head = [0u8; 2];
    let magic_ok = fs::File::open(&path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"MZ";
    if size < 5_000_000 || !magic_ok {
        let _ = fs::remove_file(&path);
        return Err("File update tidak valid".into());
    }
    // /P = tampilan progress otomatis, /UPDATE = mode update, /R = buka app lagi setelah selesai
    Command::new(&path)
        .args(["/P", "/UPDATE", "/R"])
        .spawn()
        .map_err(|e| format!("Gagal menjalankan installer: {e}"))?;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(800));
        app.exit(0);
    });
    Ok(())
}

/// Buka URL di browser default (mis. link download update).
/// URL berasal dari version.json di hosting (bukan input pengguna langsung), tapi tetap
/// diperlakukan sebagai data tidak tepercaya: tidak boleh lewat shell (cmd /C) sama sekali,
/// supaya karakter semacam `&` tidak pernah bisa dibaca sebagai perintah tambahan.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let u = url.trim();
    if !u.starts_with("https://") {
        return Err("URL tidak valid".into());
    }
    if u.chars().any(|c| c.is_control() || "&|^<>\"'%!\r\n".contains(c)) {
        return Err("URL tidak valid".into());
    }
    // rundll32 membuka URL lewat Windows Shell API (ShellExecute) langsung, tanpa cmd.exe,
    // jadi tidak ada tahap parsing shell yang bisa disalahgunakan.
    ff("rundll32.exe")
        .arg("url.dll,FileProtocolHandler")
        .arg(u)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ───────────────────────── Event dari game (kill / death) ─────────────────────────

/// Server HTTP mini di 127.0.0.1 yang menerima `GET /event?type=kill|death|clip`.
/// Dikirim oleh resource FiveM (folder fivem-resource). Cooldown 10 detik agar tidak spam.
fn spawn_event_server(app: AppHandle) {
    thread::spawn(move || {
        let port = app.state::<Shared>().lock().unwrap().settings.event_port;
        let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(_) => return,
        };
        let mut last: Option<Instant> = None;
        for conn in listener.incoming() {
            let mut s = match conn {
                Ok(s) => s,
                Err(_) => continue,
            };
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 1024];
            let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
            let _ = s.write_all(
                b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
            );
            drop(s);

            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let kind = req
                .lines()
                .next()
                .and_then(|l| l.split("type=").nth(1))
                .map(|t| {
                    t.split(|c: char| c == ' ' || c == '&')
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
                .unwrap_or_default();

            let sh = app.state::<Shared>().inner().clone();
            let (on, k, d) = {
                let e = sh.lock().unwrap();
                (e.settings.event_on, e.settings.event_kill, e.settings.event_death)
            };
            let want = (kind == "kill" && k) || (kind == "death" && d) || kind == "clip";
            if !on || !want {
                continue;
            }
            if last.map(|t| t.elapsed() < Duration::from_secs(10)).unwrap_or(false) {
                continue;
            }
            last = Some(Instant::now());
            if let Err(e) = save_clip_tagged(&app, &sh, 0, Some(kind.clone())) {
                let _ = app.emit("toast", e);
            }
        }
    });
}

#[derive(Serialize)]
struct Report {
    ffmpeg_ok: bool,
    settings: Settings,
}

/// Deteksi otomatis: ffmpeg, encoder GPU, metode capture, audio, resolusi, bitrate.
#[tauri::command]
async fn auto_detect(app: AppHandle, sh: State<'_, Shared>) -> Result<Report, String> {
    let mut s = sh.lock().unwrap().settings.clone();
    if let Ok(Some(m)) = app.primary_monitor() {
        s.screen_w = m.size().width;
        s.screen_h = m.size().height;
    }
    let found = find_ffmpeg(&s.ffmpeg_path);
    if let Some(p) = &found {
        s.ffmpeg_path = p.clone();
        s.encoder = detect_encoder(p);
        s.capture = detect_capture(p, s.monitor);
        s.audio_device = detect_audio(p);
        if s.mic_device.is_empty() {
            s.mic_device = detect_mic(p);
        }
        s.configured = true;
    }
    finalize(&mut s);
    {
        let mut e = sh.lock().unwrap();
        if let Ok(json) = serde_json::to_string_pretty(&s) {
            let _ = fs::write(&e.config_path, json);
        }
        e.settings = s.clone();
    }
    Ok(Report { ffmpeg_ok: found.is_some(), settings: s })
}

// ───────────────────────── Bip, deteksi game, tray ─────────────────────────

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn Beep(freq: u32, ms: u32) -> i32;
}

/// Bip singkat (tanpa file suara). Jangan dipanggil saat memegang lock Engine.
fn beep(app: &AppHandle, freq: u32, ms: u32) {
    let on = app
        .try_state::<Shared>()
        .map(|s| s.lock().unwrap().settings.sound)
        .unwrap_or(true);
    if !on {
        return;
    }
    #[cfg(windows)]
    thread::spawn(move || unsafe {
        Beep(freq, ms);
    });
    #[cfg(not(windows))]
    {
        let _ = (freq, ms);
    }
}

fn game_running() -> bool {
    ff("tasklist")
        .args(["/FI", "IMAGENAME eq FiveM*", "/NH"])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("GTAProcess"))
        .unwrap_or(false)
}

/// Cek proses FiveM tiap 5 detik (hampir tanpa beban). Hanya bereaksi saat status berubah.
fn spawn_game_watcher(app: AppHandle) {
    thread::spawn(move || {
        let mut was = false;
        let mut auto = false;
        loop {
            thread::sleep(Duration::from_secs(5));
            let sh = app.state::<Shared>().inner().clone();
            let enabled = sh.lock().unwrap().settings.auto_game;
            if !enabled {
                was = false;
                continue;
            }
            let now = game_running();
            if now && !was {
                let off = sh.lock().unwrap().child.is_none();
                if off && start_engine(&sh).is_ok() {
                    auto = true;
                    let _ = app.emit("toast", "FiveM terdeteksi, rekam otomatis aktif");
                }
            } else if !now && was && auto {
                let idle = sh.lock().unwrap().rec_start.is_none();
                if idle {
                    stop_engine(&sh);
                    let _ = app.emit("toast", "FiveM ditutup, rekam otomatis dimatikan");
                }
                auto = false;
            }
            was = now;
        }
    });
}

/// Buka jendela UI. Jendela dibuat ulang bila sebelumnya ditutup (memori WebView dilepas saat tertutup).
fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    if let Some(cfg) = app.config().app.windows.first() {
        if let Ok(b) = tauri::WebviewWindowBuilder::from_config(app, cfg) {
            let _ = b.build();
        }
    }
}

// ───────────────────────── Main ─────────────────────────

// ───────────────────────── Self-test (dipakai CI di Windows) ─────────────────────────
// Aktif hanya kalau env WARCLIP_SELFTEST berisi path file laporan. Tidak berpengaruh ke pemakaian biasa.

static SELFTEST_UI: Mutex<Option<String>> = Mutex::new(None);

#[tauri::command]
fn selftest_ui(json: String) {
    *SELFTEST_UI.lock().unwrap() = Some(json);
}

fn st_decode_ok(ffmpeg: &str, file: &str) -> bool {
    ff(ffmpeg)
        .args(["-v", "error", "-i", file, "-f", "null", "-"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn st_wait_new_clip(app: &AppHandle, before: usize, secs: u64) -> Option<Clip> {
    for _ in 0..secs * 2 {
        let v = list_clips(app.state::<Shared>());
        if v.len() > before {
            return v.into_iter().next();
        }
        thread::sleep(Duration::from_millis(500));
    }
    None
}

fn run_selftest(app: AppHandle, path: String) {
    // pengaman: kalau macet, tulis laporan dan keluar
    {
        let path = path.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(170));
            let _ = fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .and_then(|mut f| writeln!(f, "FAIL timeout: self-test macet lebih dari 170 detik\nRESULT: FAIL"));
            std::process::exit(2);
        });
    }
    let mut failed = false;
    let mut rep = |name: &str, ok: bool, info: String| {
        if !ok {
            failed = true;
        }
        let line = format!("{} {} :: {}\n", if ok { "PASS" } else { "FAIL" }, name, info.replace('\n', " | "));
        print!("{}", line);
        let _ = fs::OpenOptions::new().create(true).append(true).open(&path).and_then(|mut f| f.write_all(line.as_bytes()));
    };
    let sh: Shared = app.state::<Shared>().inner().clone();

    // 1. UI + backend: halaman utama harus memuat settings tanpa error
    thread::sleep(Duration::from_secs(8));
    *SELFTEST_UI.lock().unwrap() = None;
    if let Some(w) = app.get_webview_window("main") {
        let js = r#"(async()=>{const send=async o=>{try{await window.__TAURI__.core.invoke('selftest_ui',{json:JSON.stringify(o)});}catch(e){}};try{const has=(typeof S!=='undefined'&&!!S);await send({S:has,hk:has?S.hotkey_clip:null,err:(document.getElementById('err')||{}).textContent||'',ver:(document.getElementById('verTag')||{}).innerText||''});}catch(e){await send({exc:String(e)});}})()"#;
        let _ = w.eval(js);
        let mut got = None;
        for _ in 0..40 {
            if let Some(v) = SELFTEST_UI.lock().unwrap().clone() {
                got = Some(v);
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        match got.and_then(|g| serde_json::from_str::<serde_json::Value>(&g).ok()) {
            Some(v) => {
                let loaded = v["S"].as_bool().unwrap_or(false);
                let err = v["err"].as_str().unwrap_or("").to_string();
                let ver = v["ver"].as_str().unwrap_or("").to_string();
                let want = env!("CARGO_PKG_VERSION");
                rep(
                    "ui_startup",
                    loaded && err.is_empty() && ver.contains(want),
                    format!("settings_dimuat={} banner_error='{}' versi_tampil='{}' (harus memuat {})", loaded, err, ver, want),
                );
            }
            None => rep("ui_startup", false, "UI tidak membalas (halaman utama tidak jalan / invoke gagal)".into()),
        }
    } else {
        rep("ui_startup", false, "jendela utama tidak ada".into());
    }

    // 2. deteksi otomatis ffmpeg + encoder + capture
    let r = tauri::async_runtime::block_on(auto_detect(app.clone(), app.state::<Shared>()));
    let (ffmpeg, out_dir) = match r {
        Ok(r) => {
            rep(
                "auto_detect",
                r.ffmpeg_ok,
                format!("ffmpeg_ok={} encoder={} capture={} path={}", r.ffmpeg_ok, r.settings.encoder, r.settings.capture, r.settings.ffmpeg_path),
            );
            (r.settings.ffmpeg_path.clone(), r.settings.out_dir.clone())
        }
        Err(e) => {
            rep("auto_detect", false, e);
            (String::new(), String::new())
        }
    };

    if !ffmpeg.is_empty() {
        // 3. rekam otomatis (buffer)
        let before = list_clips(app.state::<Shared>()).len();
        match start_engine(&sh) {
            Err(e) => rep("start_buffer", false, e),
            Ok(()) => {
                thread::sleep(Duration::from_secs(8));
                let st = status(app.state::<Shared>());
                rep(
                    "start_buffer",
                    st.buffering && st.segments >= 2 && st.error.is_none(),
                    format!("buffering={} segmen={} error={:?} audio='{}'", st.buffering, st.segments, st.error, st.audio_note),
                );

                // audio tidak boleh membuka ulang perangkat terus-menerus
                let al = fs::read_to_string(PathBuf::from(&out_dir).join(".buffer").join("audio.log")).unwrap_or_default();
                let reopen = al.matches("membuka ulang").count();
                rep("audio_stabil", reopen <= 3, format!("buka-ulang={}", reopen));

                // 4. simpan clip (F9)
                match save_clip_impl(&app, &sh, 6) {
                    Err(e) => rep("simpan_clip", false, e),
                    Ok(()) => match st_wait_new_clip(&app, before, 30) {
                        Some(c) => {
                            let ok = c.size_mb > 0.01 && st_decode_ok(&ffmpeg, &c.path);
                            rep("simpan_clip", ok, format!("{} {:.2} MB, bisa didecode={}", c.name, c.size_mb, ok));
                        }
                        None => rep("simpan_clip", false, "clip tidak muncul dalam 30 detik".into()),
                    },
                }

                // 5. rekam manual
                let before2 = list_clips(app.state::<Shared>()).len();
                match toggle_record_impl(&app, &sh) {
                    Err(e) => rep("rekam_manual", false, e),
                    Ok(started) => {
                        thread::sleep(Duration::from_secs(9));
                        let s2 = status(app.state::<Shared>());
                        let stopped = toggle_record_impl(&app, &sh);
                        let c = st_wait_new_clip(&app, before2, 40);
                        match (started, s2.recording, stopped, c) {
                            (true, true, Ok(false), Some(c)) => {
                                let ok = c.size_mb > 0.01 && st_decode_ok(&ffmpeg, &c.path);
                                rep("rekam_manual", ok, format!("{} {:.2} MB, bisa didecode={}", c.name, c.size_mb, ok));
                            }
                            (a, b, d, c) => rep("rekam_manual", false, format!("mulai={} recording={} stop={:?} clip={}", a, b, d, c.is_some())),
                        }
                    }
                }

                // 6. matikan buffer
                stop_engine(&sh);
                let st3 = status(app.state::<Shared>());
                rep("stop_buffer", !st3.buffering, format!("buffering={}", st3.buffering));
            }
        }
    }

    // 7. cek update (butuh internet + rilis di GitHub)
    match tauri::async_runtime::block_on(check_update()) {
        Ok(i) => rep("cek_update", true, format!("balasan={}", if i.is_some() { "ada update" } else { "terbaru" })),
        Err(e) => rep("cek_update", false, e),
    }

    let line = format!("RESULT: {}\n", if failed { "FAIL" } else { "PASS" });
    print!("{}", line);
    let _ = fs::OpenOptions::new().append(true).open(&path).and_then(|mut f| f.write_all(line.as_bytes()));
    thread::sleep(Duration::from_millis(500));
    std::process::exit(if failed { 1 } else { 0 });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let _ = fs::create_dir_all(&dir);
            let cfg = dir.join("settings.json");
            let settings: Settings = fs::read_to_string(&cfg)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

            POPUP_ON.store(settings.popup, Ordering::Relaxed);
            // state HARUS terdaftar sebelum jendela apa pun dibuat: UI utama bisa memanggil command
            // begitu halamannya termuat (mis. list_clips), dan kalau state belum ada akan error.
            app.manage(Arc::new(Mutex::new(Engine {
                child: None,
                seg_dir: PathBuf::new(),
                settings: settings.clone(),
                rec_start: None,
                rec_began: None,
                stop_flag: Arc::new(AtomicBool::new(true)),
                config_path: cfg,
                marks: Vec::new(),
                audio: None,
                audio_note: String::new(),
            })));
            create_popup_window(app);

            // Pulihkan rekaman manual yang belum sempat disimpan (mis. WarClip tertutup paksa / crash
            // / mati listrik selagi record). Marker "RECORDING" hanya ada kalau record manual sedang
            // berjalan saat itu; sisa segmen digabung jadi satu clip bertanda "dipulihkan".
            {
                let buf_dir = PathBuf::from(&settings.out_dir).join(".buffer");
                let marker = buf_dir.join("RECORDING");
                if let Ok(start_str) = fs::read_to_string(&marker) {
                    let start: u64 = start_str.trim().parse().unwrap_or(u64::MAX);
                    let mut segs: Vec<u64> = segments(&buf_dir).into_iter().filter(|i| *i >= start).collect();
                    if segs.len() > 1 {
                        segs.pop(); // segmen terakhir mungkin belum selesai ditulis saat crash
                    }
                    if !segs.is_empty() {
                        let ffmpeg = settings.ffmpeg_path.clone();
                        let out_dir = settings.out_dir.clone();
                        let app_handle = app.handle().clone();
                        let buf_dir2 = buf_dir.clone();
                        thread::spawn(move || {
                            // beri waktu jendela & listener event di UI selesai dimuat
                            thread::sleep(Duration::from_millis(2500));
                            if let Some(n) =
                                concat_blocking(&app_handle, &ffmpeg, &buf_dir2, &segs, &out_dir, "pulih")
                            {
                                tag_clip(&out_dir, &n, Some("dipulihkan"));
                                let _ = app_handle.emit(
                                    "toast",
                                    format!("WarClip tertutup paksa sebelumnya — rekaman terakhir dipulihkan: {}", n),
                                );
                                let _ = app_handle.emit("clips-changed", ());
                            }
                            let _ = fs::remove_dir_all(&buf_dir2);
                        });
                    } else {
                        let _ = fs::remove_dir_all(&buf_dir);
                    }
                }
            }

            if let Err(e) = register_hotkeys(app.handle(), &settings) {
                eprintln!("{}", e);
            }

            // tray: app tetap jalan di background walau jendela ditutup
            let m_open = MenuItem::with_id(app, "open", "Buka WarClip", true, None::<&str>)?;
            let m_clip = MenuItem::with_id(app, "clip", "Simpan clip", true, None::<&str>)?;
            let m_rec = MenuItem::with_id(app, "rec", "Rekam manual (mulai/stop)", true, None::<&str>)?;
            let m_quit = MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&m_open, &m_clip, &m_rec, &m_quit])?;
            let mut tb = TrayIconBuilder::new()
                .tooltip("WarClip")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "open" => show_main(app),
                    "clip" => {
                        let sh = app.state::<Shared>().inner().clone();
                        if let Err(e) = save_clip_impl(app, &sh, 0) {
                            let _ = app.emit("toast", e);
                        }
                    }
                    "rec" => {
                        let sh = app.state::<Shared>().inner().clone();
                        if let Err(e) = toggle_record_impl(app, &sh) {
                            let _ = app.emit("toast", e);
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = ev
                    {
                        show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tb = tb.icon(icon.clone());
            }
            tb.build(app)?;

            spawn_game_watcher(app.handle().clone());
            if let Ok(p) = std::env::var("WARCLIP_SELFTEST") {
                let h = app.handle().clone();
                thread::spawn(move || run_selftest(h, p));
            }
            spawn_event_server(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            start_buffer,
            stop_buffer,
            save_clip,
            toggle_record,
            status,
            list_clips,
            reveal,
            auto_detect,
            set_meta,
            delete_clip,
            delete_clips,
            list_audio,
            list_audio_native,
            audio_levels,
            app_version,
            selftest_ui,
            install_update,
            trim_clip,
            cut_segments,
            copy_clip,
            copy_small,
            send_discord,
            discord_test,
            list_threads,
            create_thread,
            check_update,
            open_url,
            rename_clip,
            export_vertical,
            mark_moment
        ])
        .build(tauri::generate_context!())
        .expect("gagal build WarClip")
        .run(|app, ev| match ev {
            // tutup jendela = hanya menutup UI; proses tetap hidup di tray
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            tauri::RunEvent::Exit => {
                if let Some(sh) = app.try_state::<Shared>() {
                    stop_engine(sh.inner());
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_id_from_link_and_digits() {
        let id = "1498213151592123456";
        assert_eq!(parse_thread_id(id).unwrap().as_deref(), Some(id));
        let link = format!("https://discord.com/channels/111111111111111111/{}", id);
        assert_eq!(parse_thread_id(&link).unwrap().as_deref(), Some(id));
        let msg = format!("https://discord.com/channels/111111111111111111/{}/999999999999999999", id);
        assert_eq!(parse_thread_id(&msg).unwrap().as_deref(), Some(id));
        assert_eq!(parse_thread_id("  ").unwrap(), None);
        assert!(parse_thread_id("halo").is_err());
        assert!(parse_thread_id("123").is_err());
    }

    #[test]
    fn relay_urls() {
        assert_eq!(relay_url("https://a.id/warclip/", "list").unwrap(), "https://a.id/warclip/?a=list");
        assert_eq!(relay_url("https://a.id/x.php?v=1", "create").unwrap(), "https://a.id/x.php?v=1&a=create");
        assert_eq!(relay_url("https://a.id/warclip", "list").unwrap(), "https://a.id/warclip/?a=list");
        assert_eq!(relay_url("https://a.id/warclip/index.php", "list").unwrap(), "https://a.id/warclip/index.php?a=list");
        assert!(relay_url("ftp://a.id", "list").is_err());
        assert!(relay_url("http://evil.com/", "list").is_err());
    }

    #[test]
    fn sender_names() {
        assert_eq!(clean_name("  DTF - Cherr ").unwrap(), "DTF - Cherr");
        assert!(clean_name("").is_err());
        assert!(clean_name("My Discord").is_err());
        assert!(clean_name("clyde").is_err());
        assert!(clean_name(&"a".repeat(81)).is_err());
    }

    #[test]
    fn mark_offsets() {
        // clip = segmen 10..14 (2 dtk tiap segmen); penanda di segmen 12 -> 4 dtk + 1 dtk
        assert_eq!(marks_to_offsets(&[9, 12, 20], &[10, 11, 12, 13, 14]), vec![5.0]);
        assert_eq!(marks_to_offsets(&[10], &[10, 11]), vec![1.0]);
        assert!(marks_to_offsets(&[1, 2], &[10, 11]).is_empty());
        assert!(marks_to_offsets(&[1], &[]).is_empty());
    }

    #[test]
    fn clip_rename_rules() {
        assert_eq!(clean_clip_name("  war vs OMC - 4 kill ").unwrap(), "war vs OMC - 4 kill.mp4");
        assert_eq!(clean_clip_name("a.mp4").unwrap(), "a.mp4");
        assert!(clean_clip_name("").is_err());
        assert!(clean_clip_name("..").is_err());
        assert!(clean_clip_name("a/b").is_err());
        assert!(clean_clip_name("a\\b").is_err());
        assert!(clean_clip_name("a:b").is_err());
        assert!(clean_clip_name(&"x".repeat(101)).is_err());
        assert!(safe_name(&clean_clip_name("war 1").unwrap()));
    }

    #[test]
    fn vertical_modes() {
        assert!(vertical_filter("fit").is_ok());
        assert!(vertical_filter("crop").is_ok());
        assert!(vertical_filter("x").is_err());
    }

    #[test]
    fn hook_and_names() {
        assert!(check_hook("https://discord.com/api/webhooks/1/abc").is_ok());
        assert!(check_hook("https://evil.example/api/webhooks/1/abc").is_err());
        assert!(safe_name("war_20261225_101500.mp4"));
        assert!(!safe_name("..\\x.mp4"));
        assert!(!safe_name("a/b.mp4"));
    }
}
