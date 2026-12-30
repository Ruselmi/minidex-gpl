import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { spawn, execFileSync } from "node:child_process";

const PORT = 4174;
const HOST = "127.0.0.1";
const RUSHTUNE_URL = "http://127.0.0.1:7180/";
const REPO_ROOT = "C:\\Users\\rusel\\.gemini\\antigravity\\scratch\\droiduin-windows";

function resolveBin(name) {
  const dPath = path.join("D:\\cargo\\target\\release", name);
  if (fs.existsSync(dPath)) return dPath;
  return path.join(REPO_ROOT, "target", "release", name);
}

const DROIDUIN_WIN = resolveBin("droiduin-win.exe");
const WIN32_HOST = resolveBin("droiduin-win32-host.exe");
const RUSHTUNE_APK =
  "C:\\Users\\rusel\\.gemini\\antigravity\\scratch\\rushtune\\android-app\\app\\build\\outputs\\apk\\release\\rushtune-arm64-v8a-signed-release.apk";
const RUSHTUNE_JAR = "D:\\cargo\\target\\release\\rushtune-classes.jar";

function safeExec(bin, args) {
  try {
    return execFileSync(bin, args, { encoding: "utf8", timeout: 15000 }).trim();
  } catch (err) {
    return `error: ${err?.message || err}`;
  }
}

const doctorText = fs.existsSync(DROIDUIN_WIN)
  ? safeExec(DROIDUIN_WIN, ["doctor"])
  : `missing: ${DROIDUIN_WIN}`;
const inspectText =
  fs.existsSync(DROIDUIN_WIN) && fs.existsSync(RUSHTUNE_APK)
    ? safeExec(DROIDUIN_WIN, ["inspect", RUSHTUNE_APK])
    : `missing: ${DROIDUIN_WIN} or ${RUSHTUNE_APK}`;

let win32Proc = null;
let win32Logs = [];
let win32StartedAt = null;
let lastTranslate = { output: null, elapsedMs: null, exitCode: null, at: null };

function pushLog(line) {
  const trimmed = line.trim();
  if (!trimmed) return;
  const ts = new Date().toISOString().slice(11, 19);
  win32Logs.push(`[${ts}] ${trimmed}`);
  if (win32Logs.length > 50) win32Logs = win32Logs.slice(-50);
}

function startWin32Host() {
  if (win32Proc && !win32Proc.killed) {
    return { ok: true, alreadyRunning: true, pid: win32Proc.pid };
  }
  if (!fs.existsSync(WIN32_HOST)) {
    return { ok: false, error: `binary not found: ${WIN32_HOST}` };
  }
  win32Logs = [];
  win32StartedAt = new Date().toISOString();
  const proc = spawn(WIN32_HOST, [], { stdio: ["ignore", "pipe", "pipe"] });
  win32Proc = proc;
  pushLog(`started pid=${proc.pid}`);
  proc.stdout.setEncoding("utf8");
  proc.stdout.on("data", (chunk) => {
    for (const line of chunk.split(/\r?\n/)) pushLog(line);
  });
  proc.stderr.setEncoding("utf8");
  proc.stderr.on("data", (chunk) => {
    for (const line of chunk.split(/\r?\n/)) pushLog(`stderr: ${line}`);
  });
  proc.on("exit", (code, sig) => {
    pushLog(`exited code=${code} signal=${sig ?? "none"}`);
    if (win32Proc === proc) {
      win32Proc = null;
      win32StartedAt = null;
    }
  });
  return { ok: true, pid: proc.pid };
}

function stopWin32Host() {
  if (!win32Proc) return { ok: true, alreadyStopped: true };
  const pid = win32Proc.pid;
  win32Proc.kill();
  pushLog(`stop requested pid=${pid}`);
  return { ok: true, pid };
}

async function probeRushtune() {
  const start = Date.now();
  try {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 2000);
    const res = await fetch(RUSHTUNE_URL, { signal: controller.signal });
    clearTimeout(timer);
    return { up: true, status: res.status, latencyMs: Date.now() - start, url: RUSHTUNE_URL };
  } catch (err) {
    return {
      up: false,
      status: null,
      latencyMs: Date.now() - start,
      url: RUSHTUNE_URL,
      error: err?.message || String(err),
    };
  }
}

function jarStats() {
  try {
    const st = fs.statSync(RUSHTUNE_JAR);
    return {
      exists: true,
      path: RUSHTUNE_JAR,
      bytes: st.size,
      mb: Number((st.size / 1_048_576).toFixed(2)),
      mtime: st.mtime.toISOString(),
    };
  } catch {
    return { exists: false, path: RUSHTUNE_JAR };
  }
}

function runTranslate() {
  return new Promise((resolve) => {
    const start = Date.now();
    const proc = spawn(DROIDUIN_WIN, ["translate", RUSHTUNE_APK, "--out", RUSHTUNE_JAR], {
      stdio: ["ignore", "pipe", "pipe"],
    });
    let output = "";
    proc.stdout.setEncoding("utf8");
    proc.stdout.on("data", (d) => (output += d));
    proc.stderr.setEncoding("utf8");
    proc.stderr.on("data", (d) => (output += d));
    proc.on("close", (code) => {
      lastTranslate = {
        output: output.trim(),
        elapsedMs: Date.now() - start,
        exitCode: code,
        at: new Date().toISOString(),
      };
      resolve(lastTranslate);
    });
  });
}

function sendJson(res, status, data) {
  const body = JSON.stringify(data, null, 2);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  });
  res.end(body);
}

const HTML = `<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>Droiduin Windows + RushTune Monitor</title>
  <style>
    :root { color-scheme: dark; --bg: #0f1117; --card: #171a24; --border: #2a2f42; --text: #e6e8f0; --muted: #9aa3b8; --accent: #b69df8; --ok: #4ade80; --bad: #f87171; }
    * { box-sizing: border-box; }
    body { margin: 0; font-family: system-ui, -apple-system, Segoe UI, sans-serif; background: var(--bg); color: var(--text); padding: 20px; }
    header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 18px; }
    h1 { margin: 0; font-size: 20px; }
    .sub { color: var(--muted); font-size: 13px; }
    .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(360px, 1fr)); gap: 16px; }
    .card { background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 16px; display: flex; flex-direction: column; gap: 10px; }
    .card h2 { margin: 0; font-size: 15px; display: flex; align-items: center; justify-content: space-between; gap: 8px; }
    .badge { font-size: 11px; padding: 3px 8px; border-radius: 999px; font-weight: 600; border: 1px solid var(--border); }
    .badge.ok { color: var(--ok); border-color: rgba(74,222,128,.35); background: rgba(74,222,128,.08); }
    .badge.bad { color: var(--bad); border-color: rgba(248,113,113,.35); background: rgba(248,113,113,.08); }
    .row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
    button, a.btn { background: #262c40; color: var(--text); border: 1px solid var(--border); border-radius: 8px; padding: 7px 12px; font-size: 13px; cursor: pointer; text-decoration: none; }
    button:hover, a.btn:hover { border-color: var(--accent); }
    button.primary { background: #381e72; border-color: #6b4cb5; }
    pre { margin: 0; background: #0b0d12; border: 1px solid var(--border); border-radius: 8px; padding: 10px; font-size: 12px; line-height: 1.45; overflow: auto; max-height: 280px; white-space: pre-wrap; word-break: break-word; }
    .meta { font-size: 12px; color: var(--muted); }
  </style>
</head>
<body>
  <header>
    <div>
      <h1>Droiduin Windows + RushTune Monitor</h1>
      <div class="sub">Pemantauan live · auto-refresh tiap 2 detik</div>
    </div>
    <div class="meta" id="updated">-</div>
  </header>

  <div class="grid">
    <section class="card">
      <h2>RushTune Desktop Server <span class="badge bad" id="rt-badge">CHECK</span></h2>
      <div class="meta" id="rt-meta">http://127.0.0.1:7180/</div>
      <div class="row">
        <a class="btn primary" href="http://127.0.0.1:7180/" target="_blank" rel="noopener">Buka RushTune UI</a>
        <button onclick="refresh()">Refresh</button>
      </div>
    </section>

    <section class="card">
      <h2>Droiduin Win32 Host <span class="badge bad" id="w32-badge">STOPPED</span></h2>
      <div class="meta" id="w32-meta">PID: -</div>
      <div class="row">
        <button class="primary" onclick="post('/api/win32-host/start')">Start Win32 Host</button>
        <button onclick="post('/api/win32-host/stop')">Stop Win32 Host</button>
      </div>
      <pre id="w32-logs">(belum ada log)</pre>
    </section>

    <section class="card">
      <h2>Droiduin Doctor</h2>
      <pre id="doctor">memuat...</pre>
    </section>

    <section class="card">
      <h2>RushTune APK Pipeline</h2>
      <div class="meta" id="jar-meta">-</div>
      <div class="row">
        <button class="primary" id="tr-btn" onclick="rerunTranslate()">Re-run Translate</button>
      </div>
      <pre id="inspect">memuat...</pre>
      <pre id="translate" style="display:none"></pre>
    </section>
  </div>

  <script>
    async function post(url) {
      await fetch(url, { method: 'POST' });
      await refresh();
    }
    async function rerunTranslate() {
      const btn = document.getElementById('tr-btn');
      btn.disabled = true;
      btn.textContent = 'Translating...';
      try {
        await fetch('/api/translate', { method: 'POST' });
      } finally {
        btn.disabled = false;
        btn.textContent = 'Re-run Translate';
        await refresh();
      }
    }
    async function refresh() {
      const res = await fetch('/api/status');
      const d = await res.json();
      document.getElementById('updated').textContent = 'Update: ' + new Date(d.now).toLocaleTimeString();

      const rtBadge = document.getElementById('rt-badge');
      rtBadge.textContent = d.rushtune.up ? 'UP (' + d.rushtune.status + ')' : 'DOWN';
      rtBadge.className = 'badge ' + (d.rushtune.up ? 'ok' : 'bad');
      document.getElementById('rt-meta').textContent = d.rushtune.up
        ? d.rushtune.url + ' · latency ' + d.rushtune.latencyMs + ' ms'
        : d.rushtune.url + ' · ' + (d.rushtune.error || 'offline');

      const wBadge = document.getElementById('w32-badge');
      wBadge.textContent = d.win32Host.running ? 'RUNNING' : 'STOPPED';
      wBadge.className = 'badge ' + (d.win32Host.running ? 'ok' : 'bad');
      document.getElementById('w32-meta').textContent = d.win32Host.running
        ? 'PID: ' + d.win32Host.pid + ' · started ' + d.win32Host.startedAt
        : 'PID: -';
      document.getElementById('w32-logs').textContent = d.win32Host.logs.length
        ? d.win32Host.logs.join('\\n')
        : '(belum ada log)';

      document.getElementById('doctor').textContent = d.doctor;
      document.getElementById('inspect').textContent = d.inspect;
      document.getElementById('jar-meta').textContent = d.jar.exists
        ? 'JAR: ' + d.jar.path + ' (' + d.jar.mb + ' MB · ' + d.jar.mtime + ')'
        : 'JAR belum ada: ' + d.jar.path;

      const trEl = document.getElementById('translate');
      if (d.lastTranslate && d.lastTranslate.output) {
        trEl.style.display = 'block';
        trEl.textContent = 'Translate exit=' + d.lastTranslate.exitCode + ' (' + d.lastTranslate.elapsedMs + ' ms)\\n' + d.lastTranslate.output;
      }
    }
    refresh();
    setInterval(refresh, 2000);
  </script>
</body>
</html>`;

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || "/", `http://${HOST}:${PORT}`);
  if (req.method === "GET" && url.pathname === "/") {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" });
    res.end(HTML);
    return;
  }
  if (req.method === "GET" && url.pathname === "/api/status") {
    const rushtune = await probeRushtune();
    sendJson(res, 200, {
      now: new Date().toISOString(),
      rushtune,
      win32Host: {
        running: Boolean(win32Proc),
        pid: win32Proc?.pid ?? null,
        startedAt: win32StartedAt,
        logs: win32Logs,
      },
      doctor: doctorText,
      inspect: inspectText,
      jar: jarStats(),
      lastTranslate,
    });
    return;
  }
  if (req.method === "POST" && url.pathname === "/api/win32-host/start") {
    sendJson(res, 200, startWin32Host());
    return;
  }
  if (req.method === "POST" && url.pathname === "/api/win32-host/stop") {
    sendJson(res, 200, stopWin32Host());
    return;
  }
  if (req.method === "POST" && url.pathname === "/api/translate") {
    const result = await runTranslate();
    sendJson(res, 200, result);
    return;
  }
  sendJson(res, 404, { error: "not found" });
});

server.listen(PORT, HOST, () => {
  console.log(`[droiduin-monitor] listening on http://${HOST}:${PORT}/`);
});
