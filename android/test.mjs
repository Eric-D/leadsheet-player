// End-to-end test of the APK on a running emulator or device (erases the app's data):
//   DEBUG=1 android/build.sh app.apk && node android/test.mjs app.apk [screenshots-dir]
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";

const [apk, shots = "shots"] = process.argv.slice(2);
const PKG = "io.github.ericd.leadsheet";
const adb = (...a) => execFileSync("adb", a, { maxBuffer: 1 << 26, encoding: a[0] === "exec-out" ? "buffer" : "utf8" });
const sh = (cmd) => adb("shell", cmd);
mkdirSync(shots, { recursive: true });
const shot = (name) => writeFileSync(`${shots}/${name}.png`, adb("exec-out", "screencap", "-p"));

let failed = false;
function check(what, ok, seen) {
  console.log(ok ? "ok  " : "FAIL", what, ok ? "" : JSON.stringify(seen));
  failed ||= !ok;
}
async function until(what, f, seconds = 60) {
  let seen;
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(500)) {
    try { if ((seen = await f())) return check(what, true), seen; } catch (e) { seen = String(e); }
  }
  check(what, false, seen);
}

// The page, through the WebView's devtools socket.
async function evaluate(js) {
  const pid = sh(`pidof ${PKG}`).trim();
  adb("forward", "tcp:9333", `localabstract:webview_devtools_remote_${pid}`);
  const [page] = await (await fetch("http://127.0.0.1:9333/json")).json();
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  const answer = new Promise((ok) => { ws.onmessage = (m) => ok(JSON.parse(m.data)); });
  ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression: js, awaitPromise: true, returnByValue: true } }));
  const { result } = await Promise.race([answer, sleep(20000).then(() => { throw new Error("no answer"); })]);
  ws.close();
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails.exception));
  return result.result.value;
}
const songs = () => evaluate("localLib.list().then(l => l.map(s => s.title).join())");

const density = Number(sh("wm density").match(/(\d+)\s*$/)[1]) / 160;
// Tap a point of the page, given from its centre, in dp.
async function tapFromCentre(dx, dy) {
  const [w, h] = JSON.parse(await evaluate("JSON.stringify([innerWidth, innerHeight])"));
  const bar = Number(sh("dumpsys window | grep -m1 -oE 'statusBars frame=\\[0,0\\]\\[[0-9]+,[0-9]+' | grep -oE '[0-9]+$' || true").trim() || 24 * density);
  sh(`input tap ${Math.round((w / 2 + dx) * density)} ${Math.round(bar + (h / 2 + dy) * density)}`);
}

adb("install", "-r", apk);
sh(`pm clear ${PKG}`);
sh(`am start -W -n ${PKG}/.MainActivity`);
await until("the app starts", () => evaluate("window.__started === true"), 120);
await sleep(2000);
shot("1-welcome");

// Camera: the permission dialog, then a live picture.
sh(`pm grant ${PKG} android.permission.CAMERA`);
await tapFromCentre(0, -76);
await until("the camera shows a picture", () => evaluate("(document.querySelector('video') || {}).videoWidth > 0"));
await sleep(1500);
shot("2-scanner");
await evaluate("__scanStop()");
await sleep(1000);

await tapFromCentre(0, 48);
await until("local mode is remembered", () => evaluate("appSettings.isLocal()"), 20);
shot("3-local");

// A song tapped in a file manager.
sh("mkdir -p /sdcard/Download");
adb("push", "web/demo.mgu", "/sdcard/Download/demo.mgu");
sh("content call --uri content://media --method scan_volume --arg external_primary");
const id = await until("the test song is in the phone", () =>
  sh(`content query --uri content://media/external/file --projection _id --where "_display_name='demo.mgu'"`).match(/_id=(\d+)/)?.[1]);
const open = `-t application/octet-stream --grant-read-uri-permission -n ${PKG}/.MainActivity`;
sh(`am start -a android.intent.action.VIEW -d content://media/external/file/${id} ${open}`);
await until("a tapped file is added", async () => (await songs()) === "Démo libre", 30);
shot("4-opened");
sh(`am start -a android.intent.action.SEND --eu android.intent.extra.STREAM content://media/external/file/${id} ${open}`);
await sleep(4000);
check("the same file is not added twice", (await songs()) === "Démo libre", await songs());

// Still there after a restart, which opens on the library.
sh(`am force-stop ${PKG}`);
sh(`am start -W -n ${PKG}/.MainActivity`);
await until("songs survive a restart", async () => (await evaluate("window.__started === true")) && (await songs()) === "Démo libre", 90);
await sleep(2000);
shot("5-library");

// Network: the calls of the shared space get through (this public test server
// then answers 404, as it has no such page), the rest does not.
const SERVER = "https://jsonplaceholder.typicode.com";
await until("the shared space is reachable", async () => {
  // Android may close the app when Google services restart on a new emulator.
  sh(`am start -W -n ${PKG}/.MainActivity`);
  return (await evaluate(`cloud.pull("${SERVER}", "key", "space").then(String, String)`)) === "HTTP 404";
}, 90);
const other = await evaluate(`fetch("${SERVER}/todos/1").then(r => r.text(), () => "blocked")`).catch(String);
check("other addresses are blocked", other === "blocked", other);

const crash = adb("logcat", "-d", "-b", "crash");
check("no crash", !crash.includes(PKG));
if (failed) console.log(crash.slice(-4000), adb("logcat", "-d").split("\n").filter((l) => /chromium|leadsheet/i.test(l)).slice(-40).join("\n"));
process.exit(failed ? 1 : 0);
