// Startet das frisch gebaute Takt für einen Testlauf: unsichtbar, mit eigenem Datenordner und gestellter Uhr.
// Die echten Daten unter %APPDATA%\Takt bleiben unberührt.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

/**
 * `now`: Uhrzeit, mit der die App startet, etwa '2026-12-10T10:07:00'. Ohne Angabe gilt die echte.
 * `fresh: false` startet mit dem Datenordner des letzten Laufs, so als wäre die App neu geöffnet worden.
 * `visible: true` zeigt das Fenster. Nur für Dinge, die sich unsichtbar nicht prüfen lassen.
 * `args` und `env`: Aufrufzeile und zusätzliche Umgebung, etwa `--einrichten` mit `TAKT_SETUP`.
 * `program`: welches der gebauten Programme startet, sonst Takt selbst.
 */
export async function launch({ now = '', profile = 'lauf', fresh = true, port = 9340, visible = false, args = [], env = {}, program = 'Takt.exe' } = {}) {
  const exe = path.join(here, '../../target/debug', program);
  if (!fs.existsSync(exe)) throw new Error(`${program} ist noch nicht gebaut. Erst: cargo build`);
  const data = path.join(here, 'profile', profile);
  // Die Browseransicht des letzten Laufs gibt ihre Dateien manchmal erst nach ein paar Sekunden frei.
  if (fresh) fs.rmSync(data, { recursive: true, force: true, maxRetries: 40, retryDelay: 250 });
  fs.mkdirSync(data, { recursive: true });
  const child = spawn(exe, args, {
    stdio: 'ignore',
    env: {
      ...process.env,
      ...env,
      TAKT_DATA: data,
      TAKT_NOW: now,
      TAKT_HIDDEN: visible ? '' : '1',
      // Öffnet die Fernsteuerung und hält die Seite auch ohne sichtbares Fenster am Zeichnen.
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding`,
    },
  });
  // Hart beenden, wie bei einem Absturz: So lässt sich auch prüfen, was nach einer Unterbrechung passiert.
  const stop = async () => {
    child.kill();
    await sleep(400);
  };
  // Meist reichen zwei Sekunden. Auf einem ausgelasteten Rechner kann es auch eine Minute dauern.
  for (let tries = 0; tries < 360; tries++) {
    await sleep(250);
    if (child.exitCode !== null) throw new Error(`Takt hat sich sofort beendet (Code ${child.exitCode}).`);
    try {
      const page = await connect(port);
      // Erst weiter, wenn die Oberfläche steht.
      for (let i = 0; i < 40 && !(await page.ev('document.querySelector("#main")?.childElementCount > 0')); i++) await sleep(100);
      return { page, data, stop };
    } catch {
      // Die Fernsteuerung ist noch nicht bereit.
    }
  }
  await stop();
  throw new Error('Takt antwortet nicht auf die Fernsteuerung.');
}
