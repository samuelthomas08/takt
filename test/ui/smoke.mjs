// Ein Durchlauf durch die ganze App gegen ein nachgebautes YouTrack: verbinden, Uhr starten,
// Unterbrechung überstehen, Zeit nachtragen, Störung, Ziele für den Tag. Aufruf: erst `cargo build`, dann `npm run test:ui`.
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
const card = (name) => one(`aside section[aria-label="${name}"]`);
/** Die Ziele des Tages, so wie sie untereinander stehen: Ticket und was aus ihm wurde. */
const goalRows = () => c.text('aside section[aria-label="Ziele"] li');
const goals = async () => (await goalRows()).map((row) => row.match(/[A-Z]+-\d+/)?.[0] ?? row);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/** Der Kalender in Zahlen: wie viele Stundenlinien er zeigt und wie hoch eine Stunde ist. */
const sheet = () => c.ev(`(() => { const box = document.querySelector('[data-sheet]').getBoundingClientRect(); const lines = [...document.querySelectorAll('[data-hour]')].map((line) => line.getBoundingClientRect().top).filter((top) => top >= box.top && top <= box.bottom); return { hours: lines.length, hour: lines.length > 1 ? lines[1] - lines[0] : 0, width: innerWidth }; })()`);
/** Tippt auf etwas in der linken Spalte, auch wenn es dort erst nach dem Rollen zu sehen ist. */
const reach = async (selector, text) => {
  const hit = text === undefined ? 'true' : `e.textContent.includes(${JSON.stringify(text)})`;
  await c.ev(`[...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => ${hit})?.scrollIntoView({ block: 'center' })`);
  await sleep(50);
  return c.tap(selector, text);
};
/** Öffnet das Ticketfenster an einer Zeile der linken Spalte und drückt dort einen Knopf. */
const inTicket = async (rows, id, button) => {
  await reach(`${rows} li > button`, id);
  await until(async () => (await c.text('[role=dialog] button')).includes(button));
  await c.tap('[role=dialog] button', button);
};
const noticed = async () => (await c.text('aside section')).some((text) => text.includes('war zwischendurch aus'));
/** Drückt im Hinweis nach einer Unterbrechung „Durchlaufen lassen“. Kurz nach dem Start nimmt die Ansicht manchmal
 *  noch keine Eingaben an, der Griff geht dann ins Leere. Solange der Hinweis noch dasteht, deshalb noch einmal. */
const runOn = async () => {
  for (let tries = 0; tries < 3 && (await noticed()); tries++) {
    await c.tap('aside section button', 'Durchlaufen lassen');
    await until(async () => !(await noticed()), 1000);
  }
};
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

  // Die Ziele für heute schlägt Takt vor, sobald das Board gelesen ist: was offen ist und in den Tag passt.
  const proposed = await until(async () => ((await goals()).length ? goals() : null));
  check('Es gibt nur noch eine Seite', (await c.text('[aria-label="Seite"]')).length === 0 && !(await c.text('button')).includes('Geplant'), JSON.stringify(await c.text('header button, aside button')));
  check('Nach dem Verbinden stehen die Ziele für heute da', proposed && same([...proposed].sort(), ['WEB-101', 'WEB-102', 'WEB-103', 'WEB-104']), JSON.stringify(proposed));
  // WEB-102 ist morgen fällig, WEB-101 kritisch und in Arbeit: Der Termin wiegt mehr.
  check('Vorn steht, was am meisten drängt', same(proposed?.slice(0, 2), ['WEB-102', 'WEB-101']), JSON.stringify(proposed));
  check('Über den Zielen steht, wie viele erreicht sind', (await card('Ziele')).startsWith('Ziele heute 0 von 4 erreicht'), await card('Ziele'));

  // Uhr starten
  await c.key('d');
  await c.tap('aside button[aria-label="Uhr für WEB-101 starten"]');
  const running = await until(async () => (await blocks()).find((label) => label.startsWith('WEB-101') && label.endsWith('läuft')));
  check('Uhr läuft für WEB-101', running, JSON.stringify(await blocks()));

  // Takt bricht ab und startet 23 Minuten später wieder: Die Uhr endet beim letzten Lebenszeichen und lässt sich fortsetzen.
  await app.stop();
  app = await launch({ now: '2026-12-10T10:30:00', fresh: false });
  c = app.page;
  check('Hinweis nach der Unterbrechung', await until(noticed), JSON.stringify(await c.text('aside section')));
  await runOn();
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

  // Zoom: Hinein werden die Stunden höher, heraus kommen Stunden dazu. Die Seite selbst wird dabei nie größer.
  const plain = await until(async () => { const now = await sheet(); return now.hours > 1 && now; });
  await c.key('+', { ctrl: true });
  const closer = await until(async () => { const now = await sheet(); return now.hour > plain.hour * 1.2 && now; });
  check('Strg und Plus machen die Stunden höher', closer && closer.hours === plain.hours, JSON.stringify([plain, await sheet()]));
  await c.key('0', { ctrl: true });
  check('Strg und Null stellen zurück', await until(async () => Math.abs((await sheet()).hour - plain.hour) < 0.1), JSON.stringify(await sheet()));
  await c.tap('header button[aria-label="Verkleinern"]');
  const wider = await until(async () => { const now = await sheet(); return now.hours > plain.hours && now; });
  check('Verkleinern zeigt Stunden davor und danach', wider && wider.hour < plain.hour, JSON.stringify([plain, await sheet()]));
  await c.key('0', { ctrl: true });
  await until(async () => (await sheet()).hours === plain.hours);
  const noon = () => c.ev(`document.querySelector('[data-hour="720"]').getBoundingClientRect().top`);
  // Erst messen, wenn das Blatt nach dem Zurückstellen zur Ruhe gekommen ist.
  await sleep(500);
  const spot = await noon();
  // Schreibt mit, welche Höhen der Tag unterwegs hat.
  await c.ev(`(() => { window.__heights = new Set(); const note = () => { window.__heights?.add(document.querySelector('[data-sheet]').offsetHeight); if (window.__heights) requestAnimationFrame(note); }; note(); })()`);
  await c.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 900, y: spot, deltaX: 0, deltaY: -100, modifiers: 2 });
  const wheeled = await until(async () => { const now = await sheet(); return now.hour > plain.hour * 1.1 && now; });
  check('Strg und Mausrad zoomen den Kalender, nicht die Seite', wheeled && wheeled.width === plain.width, JSON.stringify([plain, await sheet()]));
  await sleep(500);
  const heights = await c.ev('(() => { const seen = [...window.__heights]; window.__heights = null; return seen; })()');
  check('Der Kalender gleitet dabei, statt zu springen', heights.length >= 4, JSON.stringify(heights));
  check('Was unter der Maus liegt, bleibt dort', Math.abs((await noon()) - spot) < 2, `${spot} → ${await noon()}`);
  await c.key('0', { ctrl: true });
  await until(async () => Math.abs((await sheet()).hour - plain.hour) < 0.1);

  // Störung in YouTrack: Der letzte Stand bleibt, ein Hinweis erscheint und verschwindet wieder.
  youtrack.fail(503);
  await c.key('r', { ctrl: true });
  check('Störung wird gemeldet', await until(async () => (await one('[role=alert]')).includes('nicht erreichbar')), await one('[role=alert]'));
  check('Tickets bleiben trotz Störung', (await c.text('aside h2')).includes('In Arbeit'));
  youtrack.fail(0);
  await c.tap('[role=alert] button', 'Erneut versuchen');
  check('Nach der Störung verschwindet der Hinweis', await until(async () => (await c.text('[role=alert]')).length === 0), await one('[role=alert]'));
  check('Erneutes Lesen lässt die Ziele, wie sie sind', same(await goals(), proposed), JSON.stringify(await goals()));

  // Ziele von Hand: Im Ticketfenster lässt sich eines streichen, Strg+Z holt es zurück.
  const list = 'aside section[aria-label="Ziele"]';
  await inTicket(list, 'WEB-104', 'Kein Ziel mehr');
  check('„Kein Ziel mehr“ streicht das Ziel', await until(async () => same(await goals(), proposed.filter((id) => id !== 'WEB-104'))) && (await one('.toast')).includes('WEB-104 ist kein Ziel mehr'), `${JSON.stringify(await goals())} ${await one('.toast')}`);
  await c.key('Escape');
  await c.key('z', { ctrl: true });
  check('Strg+Z holt das Ziel zurück', await until(async () => same(await goals(), proposed)), JSON.stringify(await goals()));

  // Die Uhr hat mit den Zielen nichts zu tun: Für ein Ticket, das kein Ziel ist, läuft sie, ohne die Liste zu ändern.
  await inTicket(list, 'WEB-104', 'Kein Ziel mehr');
  const three = await until(async () => ((await goals()).length === 3 ? goals() : null));
  await reach('aside button[aria-label="Uhr für WEB-104 starten"]');
  check('Die Uhr läuft für ein Ticket, das kein Ziel ist', await until(async () => (await card('Laufende Uhr')).includes('Suche findet')), await card('Laufende Uhr'));
  check('Die Ziele bleiben dabei, wie sie sind', same(await goals(), three), JSON.stringify(await goals()));
  await reach('aside section[aria-label="Laufende Uhr"] button', 'Pause');
  check('Nach der Pause läuft keine Uhr mehr', await until(async () => (await card('Laufende Uhr')) === ''), await card('Laufende Uhr'));

  // Ein Ziel dazu: im Ticketfenster mit „Ziel für heute“ oder mit dem kleinen Knopf an der Zeile. Es steht dann vorn.
  await inTicket('aside section:not([aria-label])', 'WEB-104', 'Ziel für heute');
  check('„Ziel für heute“ nimmt das Ticket vorn auf', await until(async () => same(await goals(), ['WEB-104', ...three])) && (await one('.toast')).includes('WEB-104 ist Ziel für heute'), `${JSON.stringify(await goals())} ${await one('.toast')}`);
  await inTicket(list, 'WEB-103', 'Kein Ziel mehr');
  await until(async () => !(await goals()).includes('WEB-103'));
  await reach('aside button[aria-label="WEB-103 als Ziel für heute"]');
  const mine = ['WEB-103', 'WEB-104', ...three.filter((id) => id !== 'WEB-103')];
  check('Der Knopf an der Zeile macht ein Ticket zum Ziel', await until(async () => same(await goals(), mine)), JSON.stringify(await goals()));
  check('Was schon Ziel ist, hat den Knopf nicht', (await c.ev('document.querySelectorAll(\'aside button[aria-label$="als Ziel für heute"]\').length')) === 0);

  // Erledigt: Das Ziel bleibt stehen und gilt als erreicht.
  await reach(`${list} button[aria-label="WEB-102 erledigt"]`);
  const reached = async () => (await goalRows()).find((row) => row.includes('WEB-102')) ?? '';
  check('„Erledigt“ macht aus dem Ziel ein erreichtes', await until(async () => (await reached()).endsWith('erreicht')) && same(await goals(), mine), JSON.stringify(await goalRows()));
  check('Der Zähler zählt es mit', (await card('Ziele')).startsWith('Ziele heute 1 von 4 erreicht'), await card('Ziele'));
  check('Aus den Listen des Boards ist es verschwunden', !(await c.text('aside section:not([aria-label]) li > button')).some((row) => row.includes('WEB-102')), JSON.stringify(await c.text('aside section:not([aria-label]) li > button')));

  // Auf der Platte: gestoppte Zeit ja, Schlüssel nein. Und YouTrack wurde nur gelesen.
  await sleep(300);
  const state = fs.readFileSync(path.join(app.data, 'state.json'), 'utf8');
  const times = fs.readFileSync(path.join(app.data, 'times.json'), 'utf8');
  check('Gestoppte Zeit ist gespeichert', times.includes('"ticket":"WEB-101"') && times.includes('"start":"10:07"'), times);
  check('Der Schlüssel steht nicht bei den Einstellungen', !state.includes('perm:'));
  check('Wann die Tickets angelegt wurden, ist mitgelesen', state.includes('"created":"2026-12-07"') && state.includes('"created":"2026-10-01"'), state.match(/"created":[^,}]*/)?.[0]);
  check('Das Projekt hat seine Farbe bekommen', state.includes('"hues":{"WEB":0}') && (await c.ev('document.querySelector("[data-entry]").className')).includes('hue-0'), state.match(/"hues":[^}]*}/)?.[0]);
  check('YouTrack wurde nur gelesen', youtrack.seen.length > 0 && youtrack.seen.every((request) => request.startsWith('GET /api/')), JSON.stringify(youtrack.seen));

  // Feste Zeit: Läuft die Uhr in die Pause hinein, endet die Arbeit am Ticket dort, wo die Pause anfängt.
  await c.key('p');
  check('P macht mit dem letzten Ticket weiter', await until(async () => (await card('Laufende Uhr')).includes('Anmeldung')), await card('Laufende Uhr'));
  // Der Zoom soll den Neustart überstehen. Gespeichert wird er, sobald das Zoomen zur Ruhe gekommen ist.
  await c.key('-', { ctrl: true });
  const zoomed = await until(async () => fs.readFileSync(path.join(app.data, 'state.json'), 'utf8').match(/"zoom":0\.8\b/));
  await app.stop();
  app = await launch({ now: '2026-12-10T12:00:20', fresh: false });
  c = app.page;
  await until(async () => (await c.text('aside section')).length > 0);
  const cut = await until(noticed);
  check('Nach dem Neustart in der Pause steht der Hinweis da', cut, `${JSON.stringify(await c.text('aside section'))} ${fs.readFileSync(path.join(app.data, 'times.json'), 'utf8')}`);
  await runOn();
  check('Die Pause hält die Uhr an', await until(async () => (await one('.toast')).includes('Pause: Uhr für WEB-101 angehalten')), `${await one('.toast')} ${JSON.stringify(await c.text('aside section'))}`);
  const held = await until(async () => (await blocks()).find((label) => label.startsWith('WEB-101') && label.endsWith('–12:00')));
  check('Die Arbeit endet, wo die Pause anfängt', held, JSON.stringify(await blocks()));
  check('Der Zoom ist gespeichert und nach dem Neustart wieder da', zoomed && (await until(async () => (await sheet()).hours > plain.hours)), JSON.stringify([plain, await sheet()]));
  await c.key('0', { ctrl: true });
  check('Nach dem Neustart am selben Tag stehen dieselben Ziele da', same(await goals(), mine) && (await reached()).endsWith('erreicht'), JSON.stringify(await goalRows()));

  // Ein Stand aus der Zeit, als Takt noch einen Zeitplan hatte: Er lädt, die Angaben zum Plan fallen weg, alles andere bleibt.
  await sleep(300);
  await app.stop();
  const file = path.join(app.data, 'state.json');
  const old = JSON.parse(fs.readFileSync(file, 'utf8'));
  old.face = 'plan';
  old.settings.defaultEstimate = 45;
  old.adjust = {
    front: ['WEB-103'],
    pins: { 'WEB-103': { date: '2026-12-10', start: 840, at: 1 } },
    planned: { 'WEB-101': { minutes: 90, estimate: 120, spent: 0 } },
    hidden: ['WEB-104'],
    done: old.adjust.done,
  };
  fs.writeFileSync(file, JSON.stringify(old));
  app = await launch({ now: '2026-12-10T12:05:00', fresh: false });
  c = app.page;
  check('Ein Stand mit dem alten Plan lädt', await until(async () => (await c.text('aside h2')).includes('In Arbeit')), JSON.stringify(await c.text('h1, aside h2')));
  // Ziele gab es damals nicht: Sie entstehen jetzt, auch mit dem Ticket, das früher „nicht einplanen“ hieß.
  const fresh = await until(async () => ((await goals()).length ? goals() : null));
  check('Aus dem alten Stand entstehen Ziele', fresh && same([...fresh].sort(), ['WEB-101', 'WEB-103', 'WEB-104']), JSON.stringify(fresh));
  check('Abgehaktes ist noch abgehakt', (await c.text('aside details')).some((text) => text.includes('Von dir abgehakt')) && (await c.ev('document.querySelector("aside details").textContent')).includes('WEB-102'), JSON.stringify(await c.text('aside details')));
  // Gelesen aus der Liste links: Der Kalender zeichnet sich im unsichtbaren Fenster nicht immer gleich nach dem Start.
  const today = async () => (await c.text('aside section')).find((text) => text.startsWith('Heute') && text.includes('10:07')) ?? '';
  check('Gestoppte Zeit ist noch da', await until(async () => (await today()).includes('WEB-101')), JSON.stringify(await c.text('aside section')));
  const kept = await until(async () => {
    const text = fs.readFileSync(file, 'utf8');
    return text.includes('"goals"') && text;
  });
  check('Die Einstellungen sind erhalten', kept && kept.includes('"defaultEstimate":45') && kept.includes('"hues":{"WEB":0}') && kept.includes('"version":2'), kept ? kept.match(/"settings":\{[^[]*/)?.[0] : 'state.json ohne Ziele');
  check('Vom alten Plan steht nichts mehr in der Datei', kept && !/"(face|front|pins|planned|hidden)"/.test(kept), kept ? kept.match(/"adjust":.*$/)?.[0] : '');

  // Kalenderabo: aufnehmen, in die Zukunft blättern, und beim Termin hält die Uhr an.
  const meetings = () => c.ev('[...document.querySelectorAll("[data-event]")].map((e) => e.dataset.event + " " + e.title)');
  const forward = () => c.ev('document.querySelector(\'header button[aria-label^="Weiter"]\').disabled');
  check('Ohne Kalenderabo führt nichts in die Zukunft', (await forward()) && (await meetings()).length === 0, JSON.stringify(await meetings()));
  await c.key(',', { ctrl: true });
  await until(async () => (await c.text('[role=dialog] nav button')).includes('Kalender'));
  await c.tap('[role=dialog] nav button', 'Kalender');
  const field = '[aria-label="Adresse des Kalenders"]';
  await until(() => c.ev(`!!document.querySelector('${field}')`));
  await fill(field, youtrack.board);
  await c.key('Enter');
  check('Was kein Kalender ist, wird abgelehnt', await until(async () => (await one('[role=dialog] [role=alert]')).length > 10), await one('[role=dialog]'));
  await fill(field, youtrack.calendar);
  await c.key('Enter');
  check('Das Abo steht in den Einstellungen', await until(async () => (await one('[data-calendar]')).includes('Team')), await one('[role=dialog]'));
  await c.key('Escape');
  await until(async () => (await c.text('[role=dialog]')).length === 0);
  check('Der Termin von heute steht im Kalender', await until(async () => same(await meetings(), ['2026-12-10 Termin mit Kunde, 14:00–15:00'])), JSON.stringify(await meetings()));
  await c.key('ArrowRight');
  check('Morgen steht der Termin aus der Serie, der Feiertag nicht', await until(async () => same(await meetings(), ['2026-12-11 Runde, 09:30–10:00'])), JSON.stringify(await meetings()));
  check('Über dem Tag steht, was ansteht und was frei bleibt', (await one('main')).includes('1 Termin, 30') && (await one('main')).includes('neben Terminen frei'), (await one('main')).slice(0, 300));
  await c.key('w');
  await c.key('ArrowRight');
  check('Auch die nächste Woche zeigt ihre Termine', await until(async () => same(await meetings(), ['2026-12-18 Runde, 09:30–10:00'])), JSON.stringify(await meetings()));
  await c.key('t');
  await c.key('d');
  await c.key('p');
  await until(async () => (await card('Laufende Uhr')) !== '');
  await sleep(300);
  const last = c.logs;
  await app.stop();
  app = await launch({ now: '2026-12-10T14:00:20', fresh: false, env: { TAKT_FILE: path.join(app.data, 'auswahl.ics') } });
  c = app.page;
  await until(noticed);
  await runOn();
  check('Der Termin hält die Uhr an', await until(async () => (await one('.toast')).includes('Termin mit Kunde: Uhr für WEB-101 angehalten')), `${await one('.toast')} ${JSON.stringify(await c.text('aside section'))}`);
  check('Die Arbeit endet, wo der Termin anfängt', await until(async () => (await blocks()).some((label) => label.endsWith('–14:00'))), JSON.stringify(await blocks()));
  check('Die Adresse des Kalenders steht nicht bei den Einstellungen', !fs.readFileSync(file, 'utf8').includes('team.ics') && fs.readFileSync(path.join(app.data, 'calendars.json'), 'utf8').includes('team.ics'));

  // Hell oder dunkel: Die Wahl gilt sofort, geht vor der von Windows und übersteht den Neustart.
  const windows = (value) => c.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value }] });
  const ground = () => c.ev('getComputedStyle(document.querySelector("[role=dialog]") ?? document.body).backgroundColor');
  const look = async (name) => {
    const choice = '[role=dialog] [aria-label="Hell oder dunkel"] button';
    await until(async () => (await c.text(choice)).includes(name));
    await c.tap(choice, name);
    await sleep(400);
  };
  await windows('dark');
  await c.key(',', { ctrl: true });
  await until(async () => (await c.text('[role=dialog] nav button')).includes('Aussehen'));
  await c.tap('[role=dialog] nav button', 'Aussehen');
  check('Ohne Wahl ist Takt dunkel wie Windows', await until(async () => (await ground()) === 'rgb(28, 28, 31)'), await ground());
  await look('Hell');
  check('„Hell“ gilt sofort, auch wenn Windows dunkel ist', await until(async () => (await ground()) === 'rgb(255, 255, 255)'), await ground());
  await windows('light');
  await look('Dunkel');
  check('„Dunkel“ gilt, auch wenn Windows hell ist', await until(async () => (await ground()) === 'rgb(28, 28, 31)'), await ground());
  check('Nach der Wahl gibt es nichts mehr zu speichern', await c.ev('[...document.querySelectorAll("[role=dialog] footer button")].find((b) => b.textContent.trim() === "Speichern").disabled'));
  await look('Wie Windows');
  check('„Wie Windows“ folgt wieder Windows', await until(async () => (await ground()) === 'rgb(255, 255, 255)'), await ground());
  // Eine einzelne Kalenderdatei: einlesen, ablösen, entfernen.
  await c.tap('[role=dialog] nav button', 'Kalender');
  const picked = path.join(app.data, 'auswahl.ics');
  const pick = async (text, button = '[role=dialog] button', label = 'Kalenderdatei auswählen') => {
    fs.writeFileSync(picked, text, 'latin1');
    await until(async () => (await c.text(button)).some((own) => own.includes(label)));
    await c.tap(button, label);
  };
  const single = (hour, title) => `BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20261210T${hour}0000\r\nDURATION:PT30M\r\nSUMMARY:${title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n`;
  const rows = () => c.ev('[...document.querySelectorAll("[data-calendar]")].map((e) => e.dataset.calendar)');
  const copies = () => fs.readdirSync(app.data).filter((name) => /^kalender-.*\.ics$/.test(name));
  await pick('Das ist kein Kalender');
  check('Eine falsche Datei wird abgelehnt', await until(async () => (await one('[role=dialog] [role=alert]')).includes('keine Kalenderdatei')), await one('[role=dialog]'));
  await pick(single('15', 'Prüfung'));
  check('Die Kalenderdatei steht in den Einstellungen', await until(async () => same(await rows(), ['Team', 'auswahl'])), JSON.stringify(await rows()));
  check('Ihr Termin steht im Kalender', await until(async () => (await meetings()).includes('2026-12-10 Prüfung, 15:00–15:30')), JSON.stringify(await meetings()));
  await pick(single('15', 'Prüfung'));
  check('Dieselbe Datei kommt nicht doppelt', await until(async () => (await one('[role=dialog] [role=alert]')).includes('kennt Takt schon')) && (await rows()).length === 2, JSON.stringify(await rows()));
  await pick(single('16', 'Abnahme'), '[aria-label="Neue Datei für auswahl"]', '');
  check('Eine neue Datei löst die alte ab', await until(async () => (await meetings()).includes('2026-12-10 Abnahme, 16:00–16:30')) && !(await meetings()).some((text) => text.includes('Prüfung')) && copies().length === 1, JSON.stringify(await meetings()));
  fs.rmSync(picked);
  await c.tap('[role=dialog] nav button', 'Aussehen');
  await look('Hell');
  await until(() => fs.readFileSync(file, 'utf8').includes('"theme":"light"'));
  last.push(...c.logs);
  await app.stop();
  app = await launch({ now: '2026-12-10T14:02:00', fresh: false });
  c = app.page;
  await windows('dark');
  await until(async () => (await meetings()).length === 2);
  check('Die Termine aus der Datei sind noch da, auch ohne das Original', (await meetings()).includes('2026-12-10 Abnahme, 16:00–16:30'), JSON.stringify(await meetings()));
  await c.key(',', { ctrl: true });
  await until(async () => (await c.text('[role=dialog] nav button')).includes('Kalender'));
  await c.tap('[role=dialog] nav button', 'Kalender');
  await until(async () => (await rows()).length === 2);
  await c.ev('document.querySelector(\'[aria-label="auswahl entfernen"]\').click()');
  await until(async () => (await c.text('[role=dialog] button')).includes('Ja, entfernen'));
  await c.tap('[role=dialog] button', 'Ja, entfernen');
  check('Entfernen löscht auch die Kopie der Datei', await until(async () => same(await rows(), ['Team']) && copies().length === 0), JSON.stringify(copies()));
  check('Nach dem Neustart ist Takt immer noch hell', await until(async () => (await ground()) === 'rgb(255, 255, 255)'), await ground());
  c.logs.push(...last);

  check('Keine Fehler in der Oberfläche',!c.logs.some((line) => line.startsWith('FEHLER') || line.startsWith('error')), c.logs.join(' | '));
} catch (error) {
  check('Durchlauf bis zum Ende', false, error.stack);
} finally {
  c.close();
  await app.stop();
  youtrack.close();
}
console.log(failed ? `\n${failed} Prüfung(en) fehlgeschlagen.` : '\nAlles in Ordnung.');
process.exit(failed ? 1 : 0);
