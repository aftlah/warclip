<?php
// WarClip relay — letakkan di hosting (PHP 8 + cURL). Token bot hanya ada di config.php, tidak pernah ke app.
declare(strict_types=1);
header('Content-Type: application/json; charset=utf-8');
header('Cache-Control: no-store');

$cfgFile = __DIR__ . '/config.php';
if (!is_file($cfgFile)) { http_response_code(500); echo json_encode(['error' => 'config.php belum dibuat']); exit; }
$cfg = require $cfgFile;

function fail(int $code, string $msg): never {
    http_response_code($code);
    echo json_encode(['error' => $msg]);
    exit;
}

// autentikasi kunci app
$key = $_SERVER['HTTP_X_WARCLIP_KEY'] ?? '';
if (!is_string($key) || $key === '' || !hash_equals((string)$cfg['app_key'], $key)) {
    usleep(300000);
    fail(401, 'Kunci salah');
}

function discord(array $cfg, string $method, string $path, ?array $body = null): array {
    $ch = curl_init(($cfg['api_base'] ?? 'https://discord.com/api/v10') . $path);
    $headers = ['Authorization: Bot ' . $cfg['bot_token'], 'User-Agent: WarClipRelay (dtf, 1.0)'];
    $opts = [
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_TIMEOUT => 15,
        CURLOPT_CUSTOMREQUEST => $method,
    ];
    if ($body !== null) {
        $headers[] = 'Content-Type: application/json';
        $opts[CURLOPT_POSTFIELDS] = json_encode($body, JSON_UNESCAPED_UNICODE);
    }
    $opts[CURLOPT_HTTPHEADER] = $headers;
    curl_setopt_array($ch, $opts);
    $raw = curl_exec($ch);
    $code = (int)curl_getinfo($ch, CURLINFO_HTTP_CODE);
    $err = curl_error($ch);
    curl_close($ch);
    if ($raw === false) fail(502, 'Gagal menghubungi Discord: ' . $err);
    $json = json_decode((string)$raw, true);
    if ($code < 200 || $code >= 300) {
        $m = is_array($json) && isset($json['message']) ? (string)$json['message'] : 'HTTP ' . $code;
        fail(502, 'Discord: ' . $m);
    }
    return is_array($json) ? $json : [];
}

$action = $_GET['a'] ?? '';
$channel = (string)$cfg['channel_id'];

if ($action === 'list') {
    // cache 20 detik supaya banyak anggota tidak membebani rate limit Discord
    $cache = sys_get_temp_dir() . '/warclip_threads_' . md5($channel) . '.json';
    if (is_file($cache) && time() - filemtime($cache) < 20) {
        echo (string)file_get_contents($cache);
        exit;
    }
    $res = discord($cfg, 'GET', '/guilds/' . rawurlencode((string)$cfg['guild_id']) . '/threads/active');
    $out = [];
    foreach (($res['threads'] ?? []) as $t) {
        if (($t['parent_id'] ?? '') === $channel) {
            $out[] = ['id' => (string)$t['id'], 'name' => (string)$t['name']];
        }
    }
    // thread terbaru (ID terbesar) di atas
    usort($out, fn($a, $b) => strcmp(str_pad($b['id'], 24, '0', STR_PAD_LEFT), str_pad($a['id'], 24, '0', STR_PAD_LEFT)));
    $json = json_encode(['threads' => $out], JSON_UNESCAPED_UNICODE);
    @file_put_contents($cache, $json);
    echo $json;
    exit;
}

if ($action === 'create') {
    if ($_SERVER['REQUEST_METHOD'] !== 'POST') fail(405, 'Harus POST');
    $in = json_decode((string)file_get_contents('php://input'), true);
    $name = trim((string)($in['name'] ?? ''));
    $name = preg_replace('/[\x00-\x1F\x7F]+/u', ' ', $name) ?? '';
    if ($name === '' || mb_strlen($name) > 100) fail(400, 'Nama thread 1-100 karakter');
    $t = discord($cfg, 'POST', '/channels/' . rawurlencode($channel) . '/threads', [
        'name' => $name,
        'type' => 11, // thread publik
        'auto_archive_duration' => 10080, // 7 hari
    ]);
    @unlink(sys_get_temp_dir() . '/warclip_threads_' . md5($channel) . '.json');
    echo json_encode(['id' => (string)$t['id'], 'name' => (string)$t['name']], JSON_UNESCAPED_UNICODE);
    exit;
}

fail(404, 'Aksi tidak dikenal');
