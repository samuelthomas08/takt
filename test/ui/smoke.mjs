// Ein Durchlauf durch die ganze App gegen ein nachgebautes YouTrack: verbinden, Uhr starten,
// Unterbrechung überstehen, Zeit nachtragen, Störung, Plan. Aufruf: erst `cargo build`, dann `npm run test:ui`.
import fs from 'node:fs';
import path from 'node:path';
import { launch } from './app.mjs';
import { KEY, startYoutrack } from './youtrack.mjs';

let failed = 0;
const check = (name, ok, detail = '') => {
  console.log(`${ok ? '  ok   ' : 'FEHLER '} ${name}${ok ? '' : `\n         ${detail}`}`);
  if (!ok) failed++;
};
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
/** Fragt so lange nach, bis die Oberfläche so weit ist. */
const until = async (probe, ms = 5000) => {
  const end = Date.now() + ms;
  let last = await probe();
  while (!last && Date.now() < end) {
    await sleep(100);
    last = await probe();
  }
  return last;
};

const youtrack = await startYoutrack();
let app = await launch({ now: '2026-12-10T10:07:00' });
let c = app.page;
const one = async (selector) => (await c.text(selector))[0] ?? '';
const blocks = () => c.ev('[...document.querySelectorAll("[data-entry] button")].map((b) => b.getAttribute("aria-label"))');
const fill = async (selector, text) => {
  const field = await c.at(selector);
  await c.click(field.x, field.y);
  await c.key('a', { ctrl: true });
  await c.type(text);
};

try {
  // Startseite: Ein falscher Schlüssel wird erklärt, der richtige verbindet.
  check('Startseite erscheint', await until(async () => (await one('h1')).includes('Dein Tag')), await one('h1'));
  await fill('input:not([type=password])', youtrack.board);
  await fill('input[type=password]', 'perm:falsch');
  await c.tap('button', 'Verbinden');
  check('Falscher Schlüssel wird abgelehnt', await until(async () => (await one('[role=alert]')).includes('nimmt diesen API-Schlüssel nicht an')), await one('[role=alert]'));
  await fill('input[type=password]', KEY);
  await c.tap('button', 'Verbinden');
  check('Richtiger Schlüssel verbindet', await until(async () => (await c.text('aside h2')).includes('In Arbeit')), JSON.stringify(await c.text('aside h2')));
  const groups = await c.text('aside h2');
  check('Spalte „Offen, Offen“ heißt „Offen“', groups.filter((name) => name === 'Offen').length === 1 && !groups.includes('Fertig'), JSON.stringify(groups));

  // Uhr starten
  await c.key('d');
  await c.tap('aside button[aria-label="Uhr für WEB-101 starten"]');
  const running = await until(async () => (await blocks()).find((label) => label.startsWith('WEB-101') && label.endsWith('läuft')));
  check('Uhr läuft für WEB-101', running, JSON.stringify(await blocks()));

  // Takt bricht ab und startet 23 Minuten später wieder: Die Uhr endet beim letzten Lebenszeichen und lässt sich fortsetzen.
  await app.stop();
  app = await launch({ now: '2026-12-10T10:30:00', fresh: false });
  c = app.page;
  check('Hinweis nach der Unterbrechung', await until(async () => (await c.text('aside section')).some((text) => text.includes('war zwischendurch aus'))), JSON.stringify(await c.text('aside section')));
  await c.tap('aside section button', 'Durchlaufen lassen');
  const mended = await until(async () => (await blocks()).find((label) => label.includes('10:07–10:30') && label.endsWith('läuft')));
  check('„Durchlaufen lassen“ setzt die Uhr fort', mended, JSON.stringify(await blocks()));
  await c.tap('aside section button', 'Pause');
  const paused = await until(async () => (await blocks()).find((label) => label.startsWith('WEB-101') && label.endsWith('10:07–10:30')));
  check('Pause hält 23 Minuten fest', paused && (await one('.toast')).includes('23 min'), `${JSON.stringify(await blocks())} ${await one('.toast')}`);

  // Zeit nachtragen: über eine freie Stelle ziehen, sagen, woran es war
  const gap = await c.at('[data-gap]');
  await c.drag({ x: gap.x, y: gap.top + 20 }, { x: gap.x, y: gap.top + 80 });
  check('Ziehen über freie Zeit fragt, woran es war', await until(async () => (await one('[role=dialog]')).includes('Trägt heute')), await one('[role=dialog]'));
  await c.type('Daily');
  await sleep(300);
  await c.key('Enter');
  const added = await until(async () => (await blocks()).find((label) => label.startsWith('ohne Ticket, Daily')));
  check('Nachgetragene Zeit steht im Kalender', added, JSON.stringify(await blocks()));
  await c.key('z', { ctrl: true });
  check('Strg+Z nimmt sie zurück', await until(async () => !(await blocks()).some((label) => label.includes('Daily'))), JSON.stringify(await blocks()));

  // Störung in YouTrack: Der letzte Stand bleibt, ein Hinweis erscheint und verschwindet wieder.
  youtrack.fail(503);
  await c.key('r', { ctrl: true });
  check('Störung wird gemeldet', await until(async () => (await one('[role=alert]')).includes('nicht erreichbar')), await one('[role=alert]'));
  check('Tickets bleiben trotz Störung', (await c.text('aside h2')).includes('In Arbeit'));
  youtrack.fail(0);
  await c.tap('[role=alert] button', 'Erneut versuchen');
  check('Nach der Störung verschwindet der Hinweis', await until(async () => (await c.text('[role=alert]')).length === 0), await one('[role=alert]'));

  // Der Plan
  await c.tap('[aria-label="Seite"] button', 'Geplant');
  const planned = await until(async () => {
    const labels = await c.ev('[...document.querySelectorAll("[data-key] button[aria-label]")].map((b) => b.getAttribute("aria-label")).filter((label) => label.includes(","))');
    return labels.length >= 3 && labels;
  });
  check('Plan verteilt die offenen Tickets', planned && planned.some((label) => label.startsWith('WEB-102')), JSON.stringify(planned));

  // Der Plan folgt der Uhr: Die 23 gestoppten Minuten fehlen schon, ohne Uhr gibt es kein „Jetzt“, mit Uhr steht ihr Ticket vorn.
  const card = (name) => one(`aside section[aria-label="${name}"]`);
  const first = async () => (await c.ev('[...document.querySelectorAll("[data-key] button[aria-label]")].map((b) => b.getAttribute("aria-label")).filter((label) => label.includes(","))'))[0] ?? '';
  const next = await card('Als Nächstes');
  check('Ohne Uhr steht links „Als Nächstes“ mit Startknopf', next.includes('Anmeldung') && next.includes('Uhr starten'), next);
  check('Gestoppte Zeit ist vom Plan schon abgezogen', next.replace(/\s/g, '').includes('1:40h') && planned[0].includes('10:30–12:00'), `${next} ${planned[0]}`);
  check('Ohne Uhr ist kein Block hervorgehoben', !planned.some((label) => label.endsWith('die Uhr läuft')), JSON.stringify(planned));
  await c.tap('aside section[aria-label="Als Nächstes"] button', 'Uhr starten');
  check('Mit Uhr zeigt die Karte das laufende Ticket', await until(async () => (await card('Laufende Uhr')).includes('Anmeldung')), await card('Laufende Uhr'));
  check('Das laufende Ticket ist der Block bei jetzt', await until(async () => (await first()).startsWith('WEB-101') && (await first()).endsWith('die Uhr läuft')), await first());
  await c.key('d');
  check('„Gemacht“ zeigt dieselbe Karte', await until(async () => (await card('Laufende Uhr')).includes('Anmeldung')), await card('Laufende Uhr'));
  await c.tap('aside section[aria-label="Laufende Uhr"] button', 'Pause');
  await c.tap('[aria-label="Seite"] button', 'Geplant');
  check('Nach der Pause steht wieder „Als Nächstes“ da', await until(async () => (await card('Als Nächstes')).includes('Uhr starten')), await card('Als Nächstes'));

  // Auf der Platte: gestoppte Zeit ja, Schlüssel nein. Und YouTrack wurde nur gelesen.
  await sleep(300);
  const state = fs.readFileSync(path.join(app.data, 'state.json'), 'utf8');
  const times = fs.readFileSync(path.join(app.data, 'times.json'), 'utf8');
  check('Gestoppte Zeit ist gespeichert', times.includes('"ticket":"WEB-101"') && times.includes('"start":"10:07"'), times);
  check('Der Schlüssel steht nicht bei den Einstellungen', !state.includes('perm:'));
  check('Das Projekt hat seine Farbe bekommen', state.includes('"hues":{"WEB":0}') && (await c.ev('document.querySelector("[data-key]").className')).includes('hue-0'), state.match(/"hues":[^}]*}/)?.[0]);
  check('YouTrack wurde nur gelesen', youtrack.seen.length > 0 && youtrack.seen.every((request) => request.startsWith('GET /api/')), JSON.stringify(youtrack.seen));
  check('Keine Fehler in der Oberfläche', !c.logs.some((line) => line.startsWith('FEHLER') || line.startsWith('error')), c.logs.join(' | '));
} catch (error) {
  check('Durchlauf bis zum Ende', false, error.stack);
} finally {
  c.close();
  await app.stop();
  youtrack.close();
}
console.log(failed ? `\n${failed} Prüfung(en) fehlgeschlagen.` : '\nAlles in Ordnung.');
process.exit(failed ? 1 : 0);
