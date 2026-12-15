// Ein nachgebautes YouTrack für Testläufe der ganzen App. Es beantwortet dieselben Adressen wie das echte
// und liefert dieselben Tickets wie core/tests/mock.
import http from 'node:http';

/** Der erfundene Schlüssel, den dieses YouTrack annimmt */
export const KEY = 'perm:test-schluessel';

const column = (ordinal, name, values, resolved) => ({ ordinal, presentation: name, isResolved: resolved, fieldValues: values.map((name) => ({ name })) });
const agile = {
  name: 'Web-Team',
  estimationField: { name: 'Estimation', localizedName: 'Schätzung' },
  columnSettings: {
    field: { name: 'State' },
    // „Offen, Offen“: So meldet YouTrack eine Spalte, deren Zustand in mehreren Projekten gleich heißt.
    columns: [column(3, 'Fertig', ['Fixed'], true), column(0, 'Offen, Offen', ['Open'], false), column(1, 'In Arbeit', ['In Progress'], false), column(2, 'Review', ['Review'], false)],
  },
};
const field = (name, value) => ({ name, projectCustomField: { field: { name } }, value });
/** `age`: angelegt so viele Tage vor dem 10.12.2026, dem Tag der Testläufe. Mittags, damit der Tag in jeder Zeitzone derselbe ist. */
const issue = (id, title, state, priority, minutes, age, due = null) => ({
  idReadable: id,
  summary: title,
  resolved: state === 'Fixed' ? 1766145600000 : null,
  created: Date.UTC(2026, 11, 10 - age, 12),
  customFields: [
    field('State', { name: state }),
    field('Priority', { name: priority }),
    field('Estimation', minutes ? { minutes, presentation: '' } : null),
    field('Spent time', null),
    field('Due Date', due),
  ],
});
const issues = [
  issue('WEB-101', 'Anmeldung schlägt mit Umlauten fehl', 'In Progress', 'Critical', 120, 3),
  issue('WEB-102', 'Export als CSV anbieten', 'Open', 'Major', 90, 20, Date.UTC(2026, 11, 11, 12)),
  issue('WEB-103', 'Texte der Startseite überarbeiten', 'Open', 'Normal', null, 45),
  issue('WEB-104', 'Suche findet keine Teilwörter', 'Review', 'Normal', 60, 70),
  issue('WEB-105', 'Alte Schnittstelle abschalten', 'Fixed', 'Minor', 240, 12),
];

/** Ein Kalender zum Abonnieren: heute um 14 Uhr, jeden Freitag eine Runde, dazu ein Feiertag, der niemanden unterbricht.
 *  Die Zeiten stehen ohne Zeitzone da und gelten damit auf jedem PC gleich. */
const calendar = [
  'BEGIN:VCALENDAR',
  'X-WR-CALNAME:Team',
  'BEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261210T140000\r\nDTEND:20261210T150000\r\nSUMMARY:Termin mit Kunde\r\nEND:VEVENT',
  'BEGIN:VEVENT\r\nUID:b\r\nDTSTART:20261204T093000\r\nDTEND:20261204T100000\r\nRRULE:FREQ=WEEKLY;BYDAY=FR\r\nSUMMARY:Runde\r\nEND:VEVENT',
  'BEGIN:VEVENT\r\nUID:c\r\nDTSTART;VALUE=DATE:20261211\r\nSUMMARY:Feiertag\r\nEND:VEVENT',
  'END:VCALENDAR',
].join('\r\n');

/** Startet das YouTrack auf diesem Rechner. `fail(503)` stellt eine Störung nach, `fail(0)` beendet sie. */
export async function startYoutrack(port = 8124) {
  let failing = 0;
  // Was ankam. Vom Schlüssel wird nur festgehalten, ob er der richtige war.
  const seen = [];
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, 'http://x');
    const send = (status, body) => {
      response.writeHead(status, { 'Content-Type': 'application/json' });
      response.end(JSON.stringify(body));
    };
    if (url.pathname === '/team.ics') {
      response.writeHead(200, { 'Content-Type': 'text/calendar; charset=utf-8' });
      return response.end(calendar);
    }
    const right = request.headers.authorization === `Bearer ${KEY}`;
    seen.push(`${request.method} ${url.pathname} ${right ? 'richtiger Schlüssel' : 'falscher Schlüssel'}`);
    if (failing) return send(failing, { error: 'x', error_description: 'Wartung' });
    if (!right) return send(401, { error: 'x', error_description: 'Invalid token' });
    if (url.pathname === '/api/users/me') return send(200, { login: 'alex', fullName: 'Alex Beispiel' });
    if (url.pathname === '/api/agiles/12-3') return send(200, agile);
    if (url.pathname === '/api/agiles/12-3/sprints/current') {
      // Wie das echte YouTrack: Was `fields` nicht verlangt, kommt nicht mit. Nachgebaut ist das nur für `created`.
      const asked = (url.searchParams.get('fields') ?? '').includes('created');
      return send(200, { issues: asked ? issues : issues.map(({ created, ...rest }) => rest) });
    }
    send(404, { error: 'x', error_description: 'Entity not found' });
  });
  await new Promise((ok, fail) => server.once('error', fail).listen(port, '127.0.0.1', ok));
  return {
    board: `http://127.0.0.1:${port}/agiles/12-3/current`,
    calendar: `http://127.0.0.1:${port}/team.ics`,
    seen,
    fail: (status) => (failing = status),
    close: () => server.close(),
  };
}
