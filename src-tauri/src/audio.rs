//! Penangkap suara native untuk WarClip.
//!
//! Alur: suara sistem (WASAPI loopback dari perangkat output) dan mikrofon ditangkap lewat cpal,
//! diubah ke stereo 48 kHz, lalu dicampur oleh penulis yang berjalan mengikuti jam dinding dan
//! dikirim ke ffmpeg sebagai PCM s16le lewat koneksi TCP di 127.0.0.1 (ffmpeg yang menyambung).
//! Penulis berbasis jam penting: loopback WASAPI tidak mengirim data saat sistem sunyi, jadi
//! celah diisi nol supaya audio tidak bergeser dari video.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};
use std::collections::VecDeque;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const RATE: u32 = 48_000;
/// Maks antrian per sumber (detik). Lebih dari ini dibuang supaya suara tidak tertinggal.
const MAX_QUEUE_SECS: f64 = 0.30;
const KEEP_QUEUE_SECS: f64 = 0.10;

// ───────────────────────── Log ─────────────────────────

#[derive(Clone)]
pub struct Logger {
    path: PathBuf,
}

impl Logger {
    pub fn new(path: PathBuf) -> Self {
        Logger { path }
    }
    pub fn log(&self, msg: &str) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = writeln!(f, "[{}] {}", chrono::Local::now().format("%H:%M:%S"), msg);
        }
    }
}

// ───────────────────────── Antrian sampel ─────────────────────────

/// Antrian sampel stereo (interleaved f32, 48 kHz) dari satu sumber.
#[derive(Default)]
pub struct Ring {
    q: Mutex<VecDeque<f32>>,
    /// puncak amplitudo sejak dibaca terakhir, skala 0..10000
    peak: AtomicU32,
}

impl Ring {
    pub fn push(&self, stereo: &[f32]) {
        if stereo.is_empty() {
            return;
        }
        let mut pk = 0.0f32;
        for s in stereo {
            pk = pk.max(s.abs());
        }
        self.peak.fetch_max((pk.min(1.0) * 10000.0) as u32, Ordering::Relaxed);
        let mut q = self.q.lock().unwrap();
        q.extend(stereo.iter().copied());
    }

    /// Ambil `frames` frame stereo ke `out` (panjang frames*2); kekurangan diisi nol.
    fn pull(&self, frames: usize, out: &mut [f32]) {
        let want = frames * 2;
        let mut q = self.q.lock().unwrap();
        let have = q.len();
        let n = want.min(have);
        for (i, v) in q.drain(..n).enumerate() {
            out[i] = v;
        }
        for v in out[n..want].iter_mut() {
            *v = 0.0;
        }
        // sumber sedikit lebih cepat dari jam kita: buang kelebihan, jaga latensi
        let max_len = (MAX_QUEUE_SECS * RATE as f64) as usize * 2;
        if q.len() > max_len {
            let keep = (KEEP_QUEUE_SECS * RATE as f64) as usize * 2;
            let drop_n = q.len() - keep;
            q.drain(..drop_n);
        }
    }

    /// Puncak (0..1) sejak panggilan terakhir.
    pub fn take_peak(&self) -> f32 {
        self.peak.swap(0, Ordering::Relaxed) as f32 / 10000.0
    }
}

// ───────────────────────── Resampler ─────────────────────────

/// Resampler linear stereo ke 48 kHz.
pub struct Resampler {
    step: f64,
    pos: f64,
    prev: [f32; 2],
    primed: bool,
}

impl Resampler {
    pub fn new(in_rate: u32) -> Self {
        Resampler { step: in_rate.max(1) as f64 / RATE as f64, pos: 0.0, prev: [0.0; 2], primed: false }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let n = input.len() / 2;
        if n == 0 {
            return;
        }
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend_from_slice(&input[..n * 2]);
            return;
        }
        if !self.primed {
            self.prev = [input[0], input[1]];
            self.primed = true;
        }
        // frame 0 = frame terakhir dari input sebelumnya, frame 1.. = input ini
        let at = |i: usize, c: usize| -> f32 {
            if i == 0 {
                self.prev[c]
            } else {
                input[(i - 1) * 2 + c]
            }
        };
        let last = n; // indeks frame terakhir pada skala gabungan
        let mut p = self.pos;
        while p + 1.0 <= last as f64 {
            let i = p.floor() as usize;
            let f = (p - i as f64) as f32;
            for c in 0..2 {
                let a = at(i, c);
                let b = at(i + 1, c);
                out.push(a + (b - a) * f);
            }
            p += self.step;
        }
        self.pos = p - last as f64;
        self.prev = [input[(n - 1) * 2], input[(n - 1) * 2 + 1]];
    }
}

/// Ubah data perangkat (channels bebas) jadi stereo interleaved.
pub fn to_stereo(data: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    match channels {
        0 => {}
        1 => {
            for s in data {
                out.push(*s);
                out.push(*s);
            }
        }
        c => {
            for fr in data.chunks_exact(c) {
                out.push(fr[0]);
                out.push(fr[1]);
            }
        }
    }
}

// ───────────────────────── Pencampur + penulis ─────────────────────────

/// Campur `frames` frame dari semua sumber jadi PCM s16le stereo (little endian) di `out`.
pub fn mix_chunk(rings: &[(Arc<Ring>, f32)], frames: usize, scratch: &mut Vec<f32>, out: &mut Vec<u8>) {
    let mut acc = vec![0.0f32; frames * 2];
    for (ring, gain) in rings {
        scratch.resize(frames * 2, 0.0);
        ring.pull(frames, scratch);
        for (a, s) in acc.iter_mut().zip(scratch.iter()) {
            *a += s * gain;
        }
    }
    out.clear();
    out.reserve(frames * 4);
    for a in acc {
        let v = (a.clamp(-1.0, 1.0) * 32767.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// Terima koneksi ffmpeg lalu kirim audio sesuai jam dinding sampai `stop` atau koneksi putus.
pub fn run_writer(listener: TcpListener, rings: Vec<(Arc<Ring>, f32)>, stop: Arc<AtomicBool>, log: Logger) {
    let _ = listener.set_nonblocking(true);
    let t_wait = Instant::now();
    let mut stream: TcpStream = loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(_) => {
                if t_wait.elapsed() > Duration::from_secs(20) {
                    log.log("ffmpeg tidak pernah menyambung ke jalur audio");
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    log.log("ffmpeg tersambung ke jalur audio");

    let t0 = Instant::now();
    let mut sent: u64 = 0;
    let (mut scratch, mut bytes) = (Vec::new(), Vec::new());
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(10));
        let target = (t0.elapsed().as_secs_f64() * RATE as f64) as u64;
        if target <= sent {
            continue;
        }
        let need = ((target - sent) as usize).min(RATE as usize); // jangan lebih dari 1 dtk sekali kirim
        mix_chunk(&rings, need, &mut scratch, &mut bytes);
        if let Err(e) = stream.write_all(&bytes) {
            log.log(&format!("jalur audio ke ffmpeg putus: {}", e));
            return;
        }
        sent += need as u64;
    }
}

// ───────────────────────── Perangkat (cpal) ─────────────────────────

#[derive(serde::Serialize, Default, Clone)]
pub struct DeviceLists {
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
}

fn dev_name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_default()
}

pub fn list_devices() -> DeviceLists {
    let host = cpal::default_host();
    let names = |it: Vec<cpal::Device>| -> Vec<String> {
        let mut v: Vec<String> = it.iter().map(dev_name).filter(|n| !n.is_empty()).collect();
        v.sort();
        v.dedup();
        v
    };
    DeviceLists {
        outputs: host.output_devices().map(|i| names(i.collect())).unwrap_or_default(),
        inputs: host.input_devices().map(|i| names(i.collect())).unwrap_or_default(),
    }
}

fn find_device(host: &cpal::Host, name: &str, output: bool) -> Option<cpal::Device> {
    if name.is_empty() || name == "default" {
        return if output { host.default_output_device() } else { host.default_input_device() };
    }
    let list: Vec<cpal::Device> = if output {
        host.output_devices().ok()?.collect()
    } else {
        host.input_devices().ok()?.collect()
    };
    list.into_iter().find(|d| dev_name(d) == name)
}

fn open_stream(
    dev: &cpal::Device,
    output: bool,
    ring: Arc<Ring>,
    err_flag: Arc<AtomicBool>,
    log: Logger,
    label: &'static str,
) -> Result<Stream, String> {
    let cfg = if output { dev.default_output_config() } else { dev.default_input_config() }
        .map_err(|e| format!("tidak bisa baca format perangkat: {}", e))?;
    let channels = cfg.channels() as usize;
    let rate = cfg.sample_rate() as u32;
    let fmt = cfg.sample_format();
    log.log(&format!("{}: {} Hz, {} saluran, {:?}", label, rate, channels, fmt));
    let sc: cpal::StreamConfig = cfg.into();

    let err_log = log.clone();
    let err_cb = move |e: cpal::Error| {
        let msg = e.to_string();
        err_log.log(&format!("{}: error stream: {}", label, msg));
        // underrun/overrun hanya glitch sesaat (sering di perangkat virtual seperti SteelSeries
        // Sonar), bukan perangkat hilang: jangan buka ulang stream, nanti berputar tanpa henti.
        let low = msg.to_lowercase();
        if low.contains("underrun") || low.contains("overrun") || low.contains("xrun") {
            return;
        }
        err_flag.store(true, Ordering::Relaxed);
    };

    let mut rs = Resampler::new(rate);
    let (mut conv, mut st, mut res) = (Vec::<f32>::new(), Vec::<f32>::new(), Vec::<f32>::new());
    let mut feed = move |ring: &Ring, data: &mut Vec<f32>| {
        to_stereo(data, channels, &mut st);
        res.clear();
        rs.process(&st, &mut res);
        ring.push(&res);
    };

    let built = match fmt {
        SampleFormat::F32 => dev.build_input_stream(
            sc,
            move |d: &[f32], _: &_| {
                conv.clear();
                conv.extend_from_slice(d);
                feed(&ring, &mut conv);
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => dev.build_input_stream(
            sc,
            move |d: &[i16], _: &_| {
                conv.clear();
                conv.extend(d.iter().map(|x| *x as f32 / 32768.0));
                feed(&ring, &mut conv);
            },
            err_cb,
            None,
        ),
        SampleFormat::I32 => dev.build_input_stream(
            sc,
            move |d: &[i32], _: &_| {
                conv.clear();
                conv.extend(d.iter().map(|x| *x as f32 / 2147483648.0));
                feed(&ring, &mut conv);
            },
            err_cb,
            None,
        ),
        other => return Err(format!("format sampel {:?} belum didukung", other)),
    };
    built.map_err(|e| format!("gagal membuka perangkat: {}", e))
}

// ───────────────────────── Capture (API untuk engine) ─────────────────────────

pub struct Capture {
    pub port: u16,
    stop: Arc<AtomicBool>,
    game: Option<Arc<Ring>>,
    mic: Option<Arc<Ring>>,
}

#[derive(Clone, Default, serde::Serialize)]
pub struct Levels {
    /// None = sumber dimatikan
    pub game: Option<f32>,
    pub mic: Option<f32>,
}

impl Capture {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn levels(&self) -> Levels {
        Levels { game: self.game.as_ref().map(|r| r.take_peak()), mic: self.mic.as_ref().map(|r| r.take_peak()) }
    }
}

fn source(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() || n.eq_ignore_ascii_case("off") {
        None
    } else {
        Some(n.to_string())
    }
}

/// Jalankan penangkapan. `game` = nama perangkat output untuk loopback ("default" = output bawaan,
/// kosong = mati), `mic` = nama mikrofon ("default" = bawaan, kosong = mati).
/// Mengembalikan None kalau kedua sumber mati. Peringatan (perangkat tidak ketemu, dll) ikut dikembalikan.
pub fn start(game: &str, mic: &str, log_path: PathBuf) -> Result<Option<(Capture, Vec<String>)>, String> {
    let (game, mic) = (source(game), source(mic));
    if game.is_none() && mic.is_none() {
        return Ok(None);
    }
    let log = Logger::new(log_path);
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("tidak bisa membuka jalur audio lokal: {}", e))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let stop = Arc::new(AtomicBool::new(false));

    let game_ring = game.as_ref().map(|_| Arc::new(Ring::default()));
    let mic_ring = mic.as_ref().map(|_| Arc::new(Ring::default()));

    let mut mix = Vec::new();
    if let Some(r) = &game_ring {
        mix.push((r.clone(), 1.0f32));
    }
    if let Some(r) = &mic_ring {
        mix.push((r.clone(), 1.0f32));
    }
    {
        let (stop, log) = (stop.clone(), log.clone());
        thread::spawn(move || run_writer(listener, mix, stop, log));
    }

    let (tx, rx) = mpsc::channel::<Option<String>>();
    let mut n_src = 0;
    for (spec, ring, output, label) in [
        (game.clone(), game_ring.clone(), true, "Suara game"),
        (mic.clone(), mic_ring.clone(), false, "Mikrofon"),
    ] {
        if let (Some(name), Some(ring)) = (spec, ring) {
            n_src += 1;
            let (stop, log, tx) = (stop.clone(), log.clone(), tx.clone());
            thread::spawn(move || source_thread(name, ring, output, label, stop, log, tx));
        }
    }
    drop(tx);
    let mut warns = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(6);
    for _ in 0..n_src {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Some(w)) => warns.push(w),
            Ok(None) => {}
            Err(_) => {
                warns.push("perangkat audio lambat merespons".into());
                break;
            }
        }
    }
    Ok(Some((Capture { port, stop, game: game_ring, mic: mic_ring }, warns)))
}

/// Satu sumber audio dengan siklus hidupnya sendiri: buka, jalan, buka ulang kalau perangkat
/// berubah, dan coba lagi tiap 10 detik kalau gagal (tanpa mengganggu sumber lain).
fn source_thread(
    name: String,
    ring: Arc<Ring>,
    output: bool,
    label: &'static str,
    stop: Arc<AtomicBool>,
    log: Logger,
    first_report: mpsc::Sender<Option<String>>,
) {
    let mut first = Some(first_report);
    let mut last_err = String::new();
    while !stop.load(Ordering::Relaxed) {
        let host = cpal::default_host();
        let err = Arc::new(AtomicBool::new(false));
        let opened: Result<Stream, String> = (|| {
            let d = find_device(&host, &name, output).ok_or_else(|| format!("perangkat '{}' tidak ditemukan", name))?;
            log.log(&format!("{}: membuka '{}'", label, dev_name(&d)));
            let s = open_stream(&d, output, ring.clone(), err.clone(), log.clone(), label)?;
            s.play().map_err(|e| format!("gagal memulai: {}", e))?;
            Ok(s)
        })();
        match opened {
            Ok(stream) => {
                last_err.clear();
                if let Some(tx) = first.take() {
                    let _ = tx.send(None);
                }
                log.log(&format!("{}: aktif", label));
                while !stop.load(Ordering::Relaxed) && !err.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(200));
                }
                drop(stream);
                if !stop.load(Ordering::Relaxed) {
                    log.log(&format!("{}: perangkat berubah, membuka ulang", label));
                    thread::sleep(Duration::from_millis(800));
                }
            }
            Err(e) => {
                let msg = format!("{}: {}", label, e);
                if let Some(tx) = first.take() {
                    let _ = tx.send(Some(msg.clone()));
                }
                if msg != last_err {
                    log.log(&format!("peringatan: {}", msg));
                    last_err = msg;
                }
                for _ in 0..50 {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    log.log(&format!("{}: berhenti", label));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, rate: f64, secs: f64) -> Vec<f32> {
        let n = (rate * secs) as usize;
        let mut v = Vec::with_capacity(n * 2);
        for i in 0..n {
            let s = (2.0 * std::f64::consts::PI * freq * i as f64 / rate).sin() as f32 * 0.5;
            v.push(s);
            v.push(s);
        }
        v
    }

    #[test]
    fn stereo_conversion() {
        let mut o = Vec::new();
        to_stereo(&[0.1, 0.2], 1, &mut o);
        assert_eq!(o, vec![0.1, 0.1, 0.2, 0.2]);
        to_stereo(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 6, &mut o);
        assert_eq!(o, vec![1.0, 2.0]);
        to_stereo(&[1.0, 2.0, 3.0, 4.0], 2, &mut o);
        assert_eq!(o, vec![1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn resample_length_and_pitch() {
        // 44.1 kHz -> 48 kHz: jumlah frame ~ 48/44.1, nada 1 kHz tetap 1 kHz
        let mut r = Resampler::new(44_100);
        let input = sine(1000.0, 44_100.0, 1.0);
        let mut out = Vec::new();
        // umpan per blok kecil seperti callback sungguhan
        for ch in input.chunks(882) {
            r.process(ch, &mut out);
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48_000).abs() < 8, "frames={}", frames);
        let mut crossings = 0;
        for i in 1..frames {
            if out[(i - 1) * 2] <= 0.0 && out[i * 2] > 0.0 {
                crossings += 1;
            }
        }
        assert!((crossings as i64 - 1000).abs() <= 2, "crossings={}", crossings);
        // tanpa lompatan besar antar blok
        let mut maxjump = 0.0f32;
        for i in 1..frames {
            maxjump = maxjump.max((out[i * 2] - out[(i - 1) * 2]).abs());
        }
        assert!(maxjump < 0.2, "maxjump={}", maxjump);
    }

    #[test]
    fn resample_passthrough_48k() {
        let mut r = Resampler::new(48_000);
        let input = sine(440.0, 48_000.0, 0.1);
        let mut out = Vec::new();
        r.process(&input, &mut out);
        assert_eq!(out, input);
    }

    #[test]
    fn ring_zero_fill_and_peak() {
        let ring = Ring::default();
        ring.push(&[0.5, -0.25, 0.1, 0.1]);
        let mut o = vec![9.0; 8];
        ring.pull(4, &mut o);
        assert_eq!(o, vec![0.5, -0.25, 0.1, 0.1, 0.0, 0.0, 0.0, 0.0]);
        assert!((ring.take_peak() - 0.5).abs() < 1e-3);
        assert_eq!(ring.take_peak(), 0.0);
    }

    #[test]
    fn ring_drops_backlog() {
        let ring = Ring::default();
        let big = vec![0.1f32; (RATE as usize) * 2]; // 1 detik
        ring.push(&big);
        let mut o = vec![0.0; 2];
        ring.pull(1, &mut o);
        let left = ring.q.lock().unwrap().len() / 2;
        assert!(left <= (KEEP_QUEUE_SECS * RATE as f64) as usize + 1, "left={}", left);
    }

    #[test]
    fn mixing_sums_and_clips() {
        let a = Arc::new(Ring::default());
        let b = Arc::new(Ring::default());
        a.push(&[0.6, 0.6, 0.6, 0.6]);
        b.push(&[0.7, -0.2, 0.7, -0.2]);
        let (mut sc, mut out) = (Vec::new(), Vec::new());
        mix_chunk(&[(a, 1.0), (b, 1.0)], 2, &mut sc, &mut out);
        let s: Vec<i16> = out.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(s.len(), 4);
        assert_eq!(s[0], 32767); // 0.6+0.7 di-clip
        assert!((s[1] as f32 - 0.4 * 32767.0).abs() < 2.0);
    }

    /// Uji ujung ke ujung dengan ffmpeg sungguhan (dilewati kalau ffmpeg tidak ada):
    /// game bersuara 0-1 dtk lalu SUNYI TOTAL (tanpa data, seperti loopback WASAPI) 1-2.5 dtk,
    /// lalu bersuara lagi; mikrofon baru masuk di detik ke-1.5. Durasi audio harus tetap sama dengan video.
    #[test]
    fn writer_keeps_sync_with_real_ffmpeg() {
        use std::process::{Command, Stdio};
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
            eprintln!("ffmpeg tidak ada, tes dilewati");
            return;
        }
        let dir = std::env::temp_dir().join(format!("wc_audio_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.mp4");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let game = Arc::new(Ring::default());
        let mic = Arc::new(Ring::default());
        let stop = Arc::new(AtomicBool::new(false));
        let log = Logger::new(dir.join("audio.log"));
        let w = {
            let (g, m, st, lg) = (game.clone(), mic.clone(), stop.clone(), log.clone());
            thread::spawn(move || run_writer(listener, vec![(g, 1.0), (m, 1.0)], st, lg))
        };

        let mut ff = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=30"])
            .args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"])
            .arg(format!("tcp://127.0.0.1:{}", port))
            .args(["-t", "4", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "128k", "-af", "aresample=async=1000"])
            .arg(&out)
            .stdin(Stdio::null())
            .spawn()
            .unwrap();

        // sumber sintetis: dorong data seperti callback perangkat (blok 10 ms), tapi hanya di jendela tertentu
        let t0 = Instant::now();
        let src = {
            let (g, m) = (game.clone(), mic.clone());
            thread::spawn(move || {
                let tone = |f: f64, n0: usize, n: usize| -> Vec<f32> {
                    let mut v = Vec::with_capacity(n * 2);
                    for i in n0..n0 + n {
                        let x = (2.0 * std::f64::consts::PI * f * i as f64 / RATE as f64).sin() as f32 * 0.4;
                        v.push(x);
                        v.push(x);
                    }
                    v
                };
                let mut i = 0usize;
                while t0.elapsed() < Duration::from_millis(4300) {
                    let t = t0.elapsed().as_secs_f64();
                    let game_on = t < 1.0 || t > 2.5;
                    let mic_on = t > 1.5;
                    if game_on {
                        g.push(&tone(440.0, i, 480));
                    }
                    if mic_on {
                        m.push(&tone(880.0, i, 480));
                    }
                    i += 480;
                    thread::sleep(Duration::from_millis(10));
                }
            })
        };
        let ok = ff.wait().unwrap().success();
        stop.store(true, Ordering::Relaxed);
        src.join().unwrap();
        let _ = w.join();
        assert!(ok, "ffmpeg gagal");

        let probe = |sel: &str| -> f64 {
            let o = Command::new("ffprobe")
                .args(["-v", "error", "-select_streams", sel, "-show_entries", "stream=duration", "-of", "csv=p=0"])
                .arg(&out)
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(-1.0)
        };
        let (dv, da) = (probe("v:0"), probe("a:0"));
        eprintln!("durasi video={} audio={}", dv, da);
        assert!(dv > 3.5, "video terlalu pendek: {}", dv);
        assert!((dv - da).abs() < 0.35, "audio tidak sinkron: video={} audio={}", dv, da);

        // pastikan audio benar-benar ada isinya (tidak sunyi total)
        let vd = Command::new("ffmpeg")
            .args(["-hide_banner", "-i"])
            .arg(&out)
            .args(["-af", "volumedetect", "-vn", "-f", "null", "-"])
            .output()
            .unwrap();
        let txt = String::from_utf8_lossy(&vd.stderr).to_string();
        let mean: f64 = txt
            .split("mean_volume: ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .and_then(|x| x.parse().ok())
            .unwrap_or(-99.0);
        eprintln!("mean_volume={} dB", mean);
        assert!(mean > -35.0, "audio terlalu sunyi: {} dB", mean);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
