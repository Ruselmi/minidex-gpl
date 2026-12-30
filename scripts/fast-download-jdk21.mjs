import fs from "node:fs";
import path from "node:path";

const url = process.argv[2] || "https://aka.ms/download-jdk/microsoft-jdk-21-windows-x64.zip";
const out = process.argv[3] || "C:\\Users\\rusel\\AppData\\Local\\Droiduin\\jdk21.zip";
const parts = Number(process.argv[4] || 8);

fs.mkdirSync(path.dirname(out), { recursive: true });

const h = await fetch(url, { method: "HEAD", redirect: "follow" });
const finalUrl = h.url;
const total = Number(h.headers.get("content-length") || 0);
console.log(`URL: ${finalUrl}`);
console.log(`SIZE: ${(total / 1048576).toFixed(2)} MB | ACCEPT-RANGES: ${h.headers.get("accept-ranges")}`);
if (!total) throw new Error("No Content-Length returned");

const chunk = Math.ceil(total / parts);
const fd = fs.openSync(out, "w");
fs.ftruncateSync(fd, total);
let done = 0;
const t0 = Date.now();
const progress = setInterval(() => {
  const s = (Date.now() - t0) / 1000;
  const mb = done / 1048576;
  console.log(`progress: ${mb.toFixed(1)}/${(total / 1048576).toFixed(1)} MB (${(mb / Math.max(s, 0.1)).toFixed(2)} MB/s)`);
}, 10000);

try {
  await Promise.all(
    Array.from({ length: parts }, async (_, i) => {
      const start = i * chunk;
      const end = Math.min(total - 1, start + chunk - 1);
      for (let attempt = 1; attempt <= 3; attempt++) {
        let written = 0;
        try {
          const res = await fetch(finalUrl, { headers: { Range: `bytes=${start}-${end}` } });
          if (res.status !== 206) throw new Error(`part ${i} status ${res.status}`);
          let pos = start;
          for await (const buf of res.body) {
            fs.writeSync(fd, buf, 0, buf.length, pos);
            pos += buf.length;
            written += buf.length;
            done += buf.length;
          }
          if (pos - 1 !== end) throw new Error(`part ${i} short read`);
          return;
        } catch (err) {
          done -= written;
          if (attempt === 3) throw err;
        }
      }
    }),
  );
} finally {
  clearInterval(progress);
  fs.closeSync(fd);
}

const s = (Date.now() - t0) / 1000;
console.log(`DONE: ${(total / 1048576).toFixed(2)} MB in ${s.toFixed(1)}s (${(total / 1048576 / s).toFixed(2)} MB/s)`);
