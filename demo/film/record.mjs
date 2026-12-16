// record.mjs : render the film into an MP4, frame by frame, sped up.
//   node record.mjs [out.mp4]   env SPEED (1.25), FPS (30), WIDTH (1440), HEIGHT (900),
//                               SCALE (1.3333: 1920x1200 out), FROM/TO (film seconds), CHROME
// It opens index.html?capture in headless Chromium (Playwright's cached build, or
// CHROME), asks the page to draw each moment with renderAt(), screenshots it over
// the DevTools protocol, and pipes the frames to ffmpeg (OpenH264). Every frame is
// drawn at its exact time, so the video is smooth however slowly the page renders.
import {spawn} from 'node:child_process';
import {existsSync, readdirSync, mkdtempSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, dirname, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const out = resolve(process.argv[2] || join(here, 'ceek-film.mp4'));
const SPEED = Number(process.env.SPEED || 1.25), FPS = Number(process.env.FPS || 30);
const WIDTH = Number(process.env.WIDTH || 1440), HEIGHT = Number(process.env.HEIGHT || 900), SCALE = Number(process.env.SCALE || 4 / 3);

function chrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const root = join(process.env.HOME, '.cache/ms-playwright');
  const builds = existsSync(root) ? readdirSync(root).filter(d => /^chromium-\d+$/.test(d)).sort() : [];
  for (const b of builds.reverse()) { const p = join(root, b, 'chrome-linux64/chrome'); if (existsSync(p)) return p; }
  throw new Error('no Chromium found: set CHROME to a chrome binary');
}

const profile = mkdtempSync(join(tmpdir(), 'ceek-film-'));
const port = 9300 + Math.floor(Math.random() * 600);
const browser = spawn(chrome(), ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, '--no-first-run',
  '--hide-scrollbars', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--allow-file-access-from-files', 'about:blank'], {stdio: 'ignore'});
const sleep = ms => new Promise(r => setTimeout(r, ms));

let ws, id = 0; const waiting = new Map();
function send(method, params = {}, sessionId) {
  const msg = {id: ++id, method, params}; if (sessionId) msg.sessionId = sessionId;
  return new Promise((res, rej) => { waiting.set(msg.id, {res, rej}); ws.send(JSON.stringify(msg)); });
}

try {
  let ver;
  for (let k = 0; k < 100 && !ver; k++) { try { ver = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); } catch { await sleep(100); } }
  if (!ver) throw new Error('Chromium did not start');
  ws = new WebSocket(ver.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  ws.onmessage = e => { const m = JSON.parse(e.data); const w = waiting.get(m.id); if (!w) return; waiting.delete(m.id); m.error ? w.rej(new Error(m.error.message)) : w.res(m.result); };

  const {targetId} = await send('Target.createTarget', {url: 'about:blank'});
  const {sessionId: s} = await send('Target.attachToTarget', {targetId, flatten: true});
  await send('Emulation.setDeviceMetricsOverride', {width: WIDTH, height: HEIGHT, deviceScaleFactor: SCALE, mobile: false}, s);
  await send('Page.enable', {}, s);
  await send('Page.navigate', {url: 'file://' + join(here, 'index.html') + '?capture'}, s);
  const ev = async expr => (await send('Runtime.evaluate', {expression: expr, awaitPromise: true, returnByValue: true}, s)).result.value;
  for (let k = 0; k < 300 && !(await ev('window.READY === true').catch(() => false)); k++) await sleep(100);
  if (!(await ev('window.READY === true'))) throw new Error('the page did not get ready: ' + await ev("document.getElementById('load').textContent"));
  await ev('document.fonts.ready.then(() => true)');

  const total = (await ev('window.renderAt(0, 0)')).total;
  const from = Number(process.env.FROM || 0), to = Math.min(total, Number(process.env.TO || total));
  const step = SPEED / FPS, frames = Math.ceil((to - from) / step);
  const ff = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', String(FPS), '-i', '-',
    '-c:v', 'libopenh264', '-b:v', '3500k', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', out], {stdio: ['pipe', 'inherit', 'inherit']});
  const started = Date.now();
  for (let f = 0; f < frames; f++) {
    const tt = from + f * step, info = await ev(`window.renderAt(${tt}, ${f ? step : 0})`);
    const {data} = await send('Page.captureScreenshot', {format: 'jpeg', quality: 92}, s);
    if (!ff.stdin.write(Buffer.from(data, 'base64'))) await new Promise(r => ff.stdin.once('drain', r));
    if (f % (FPS * 5) === 0) console.log(`frame ${f}/${frames}  film ${tt.toFixed(1)}s  ${info.scene}  ${((Date.now() - started) / 1000).toFixed(0)}s elapsed`);
  }
  ff.stdin.end();
  const code = await new Promise(r => ff.on('close', r));
  if (code) throw new Error('ffmpeg exited ' + code);
  console.log(`wrote ${out}: ${frames} frames, ${(frames / FPS).toFixed(1)} s at ${SPEED}x`);
} finally {
  try { ws && ws.close(); } catch {}
  browser.kill();
  await sleep(300);
  rmSync(profile, {recursive: true, force: true});
}
