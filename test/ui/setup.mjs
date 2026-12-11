// Einrichten, aus der App heraus aktualisieren, entfernen: einmal ganz durch, unsichtbar und in einem Testordner.
// Windows erfährt davon nichts: kein Eintrag, keine Verknüpfung außerhalb des Ordners, das echte Takt bleibt in Ruhe.
// Aufruf: erst `cargo build`, dann `cargo build -p takt-setup`, dann `npm run test:setup`.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './app.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, 'profile', 'setup-ziel');
const program = path.join(root, 'Programm');
const version = fs.readFileSync(path.join(here, '../../Cargo.toml'), 'utf8').match(/^version = "(.+)"/m)[1];
const setupFile = fs.readFileSync(path.join(here, '../../target/debug/Takt-Setup.exe'));

let failed = 0;
const check = (name, ok, detail = '') => {
  console.log(`${ok ? '  ok   ' : 'FEHLER '} ${name}${ok ? '' : `\n         ${detail}`}`);
  if (!ok) failed++;
};
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const until = async (probe, ms = 8000) => {
  const end = Date.now() + ms;
  let last = await probe();
  while (!last && Date.now() < end) {
    await sleep(150);
    last = await probe();
  }
  return last;
};
const files = () => (fs.existsSync(root) ? fs.readdirSync(root, { recursive: true }).map((file) => file.replaceAll('\\', '/')).sort() : []);
const env = { TAKT_SETUP: root };
/** Ein Klick, der das Fenster schließt: Darauf kommt keine Antwort mehr, also nicht darauf warten. */
const leave = async (c, text) => {
  c.tap('button', text).catch(() => {});
  await sleep(1500);
  c.close();
};

/** Ein nachgebautes GitHub mit einer einzigen, viel neueren Veröffentlichung, deren Setup das eben gebaute ist. */
const github = async () => {
  const seen = [];
  const server = http.createServer((request, response) => {
    seen.push(`${request.method} ${request.url}`);
    const base = `http://${request.headers.host}`;
    if (request.url === '/releases/latest') {
      const asset = {
        name: 'Takt-Setup-99.0.0.exe',
        browser_download_url: `${base}/laden/Takt-Setup-99.0.0.exe`,
        size: setupFile.length,
        digest: `sha256:${crypto.createHash('sha256').update(setupFile).digest('hex')}`,
      };
      response.setHeader('Content-Type', 'application/json');
      response.end(JSON.stringify({ tag_name: 'v99.0.0', body: 'Neu in dieser Fassung:\n- Alles ist besser', html_url: `${base}/seite`, assets: [asset] }));
    } else if (request.url === '/laden/Takt-Setup-99.0.0.exe') {
      response.setHeader('Content-Type', 'application/octet-stream');
      response.end(setupFile);
    } else {
      response.statusCode = 404;
      response.end();
    }
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  return { api: `http://127.0.0.1:${server.address().port}`, seen, close: () => server.close() };
};

fs.rmSync(root, { recursive: true, force: true, maxRetries: 40, retryDelay: 250 });
const mock = await github();
try {
  // 1. Die Setup-Datei packt aus und richtet ein.
  let app = await launch({ program: 'Takt-Setup.exe', profile: 'setup-a', port: 9341, env });
  let c = app.page;
  const title = async () => (await c.text('h1'))[0] ?? '';
  check('Setup zeigt das Einrichten', await until(async () => (await title()) === 'Takt einrichten'), await title());
  check('Es nennt die Version', (await c.text('main p'))[0]?.includes(`Version ${version}`), JSON.stringify(await c.text('main p')));
  await c.tap('button', 'Einrichten');
  check('Einrichten wird fertig', await until(async () => (await title()) === 'Takt ist eingerichtet'), await title());
  const installed = files();
  check(
    'Programm und Verknüpfung im Startmenü liegen da',
    ['Programm/Takt.exe', 'Programm/WebView2Loader.dll', 'Startmenü/Takt.lnk'].every((file) => installed.includes(file)),
    installed.join(', '),
  );
  check('Ohne Auftrag keine Verknüpfung auf dem Desktop', !installed.includes('Desktop/Takt.lnk'), installed.join(', '));
  check('Keine Fehler im Fenster', !c.logs.some((line) => line.startsWith('FEHLER') || line.startsWith('error')), c.logs.join(' | '));
  await leave(c, 'Schließen');

  // 2. Die App findet eine neuere Fassung, lädt ihr Setup, beendet sich, und das Setup spielt sie ein.
  fs.writeFileSync(path.join(program, 'version.txt'), '0.0.1');
  app = await launch({ profile: 'setup-b', port: 9342, now: '2026-12-10T10:07:00', env: { ...env, TAKT_UPDATE: mock.api } });
  c = app.page;
  await c.tap('button', 'Mit Beispielen ansehen');
  const hint = 'button[aria-label="Update auf Version 99.0.0 ansehen"]';
  check('Die App meldet die neuere Fassung', await until(async () => (await c.text(hint)).length === 1), JSON.stringify(mock.seen));
  await c.tap(hint);
  const dialog = async () => (await c.text('[role=dialog]'))[0] ?? '';
  check('Die Einstellungen zeigen, was neu ist', await until(async () => (await dialog()).includes('Alles ist besser')), await dialog());
  // Danach beendet sich die App selbst.
  c.tap('[role=dialog] button', 'Jetzt aktualisieren').catch(() => {});
  const updated = await until(() => fs.readFileSync(path.join(program, 'version.txt'), 'utf8') === version, 60000);
  check('Das Update ist eingespielt', updated, `version.txt: ${fs.readFileSync(path.join(program, 'version.txt'), 'utf8')}, gesehen: ${mock.seen.join(', ')}`);
  check('Geladen wurde nur von dem einen Server', mock.seen.every((request) => request.startsWith('GET /')) && mock.seen.includes('GET /laden/Takt-Setup-99.0.0.exe'), mock.seen.join(', '));
  c.close();
  await app.stop();
  await sleep(4000);

  // 3. Ein zweiter Lauf der Setup-Datei erkennt, dass Takt schon da ist.
  app = await launch({ program: 'Takt-Setup.exe', profile: 'setup-c', port: 9343, env });
  c = app.page;
  check('Setup erkennt das eingerichtete Takt', await until(async () => (await c.text('h1'))[0] === 'Takt neu einrichten'), JSON.stringify(await c.text('h1')));
  await leave(c, 'Abbrechen');

  // 4. Entfernen nimmt alles wieder weg, was das Einrichten angelegt hat.
  app = await launch({ profile: 'setup-d', port: 9344, args: ['--entfernen', '--ziel', program], env });
  c = app.page;
  check('Entfernen fragt erst', await until(async () => (await c.text('h1'))[0] === 'Takt entfernen'), JSON.stringify(await c.text('h1')));
  await c.tap('button', 'Entfernen');
  check('Entfernen wird fertig', await until(async () => (await c.text('h1'))[0] === 'Takt ist entfernt'), JSON.stringify(await c.text('h1')));
  const left = files();
  check('Programm und Verknüpfung sind weg', !left.some((file) => file.includes('Takt')), left.join(', '));
  check('Die Daten sind geblieben', fs.existsSync(path.join(app.data, 'webview-einrichten')) || fs.existsSync(app.data));
  await leave(c, 'Schließen');
  await app.stop();
} catch (error) {
  check('Durchlauf bis zum Ende', false, error.stack);
} finally {
  mock.close();
}
console.log(failed ? `\n${failed} Prüfung(en) fehlgeschlagen.` : '\nAlles in Ordnung.');
process.exit(failed ? 1 : 0);
