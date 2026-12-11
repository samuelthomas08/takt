//! Der Weg übers Netz, gegen ein nachgebautes YouTrack

mod mock;

use std::net::TcpListener;

use mock::{KEY, Mock};
use takt_core::youtrack::{Board, Client, Problem, ProblemKind, Snapshot};

fn read(address: &str, key: &str) -> Result<Snapshot, Problem> {
    Client::new(&Board::parse(address)?, key)?.read("")
}

fn problem(address: &str, key: &str) -> (ProblemKind, String) {
    let problem = read(address, key).unwrap_err();
    (problem.kind, problem.detail)
}

#[test]
fn liest_das_board_mit_dem_schluessel() {
    let mock = Mock::start();
    let client = Client::new(&Board::parse(&mock.board()).unwrap(), &format!("  {KEY}\n")).unwrap();
    assert_eq!(client.user().unwrap(), "Alex Beispiel");

    let board = client.read("").unwrap();
    assert_eq!(board.name, "Web-Team");
    let columns: Vec<_> = board.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(columns, ["Offen", "In Arbeit", "Review", "Fertig"]);
    let tickets: Vec<_> = board.tickets.iter().map(|t| (t.id.as_str(), t.estimate, t.resolved)).collect();
    assert_eq!(
        tickets,
        [
            ("WEB-101", Some(120), false),
            ("WEB-102", Some(90), false),
            ("WEB-103", None, false),
            ("WEB-104", Some(60), false),
            ("WEB-105", Some(240), true),
        ]
    );
    // Wann ein Ticket angelegt wurde, liefert YouTrack nur, wenn danach gefragt wird.
    let created: Vec<_> = board.tickets.iter().map(|t| t.created.map(|date| date.to_string()).unwrap_or_default()).collect();
    assert_eq!(created, ["2026-12-07", "2026-11-20", "2026-10-26", "2026-10-01", "2026-11-28"]);

    // Nie etwas anderes als Lesen, und der Schlüssel steht nur in der Kopfzeile.
    let key = format!("Bearer {KEY}");
    let expected = ["users/me", "agiles/12-3", "agiles/12-3/sprints/current"].map(|path| format!("GET /api/{path} {key}"));
    assert_eq!(mock.state().seen, expected);
}

#[test]
fn erklaert_was_mit_dem_schluessel_nicht_stimmt() {
    let mock = Mock::start();
    let (kind, detail) = problem(&mock.board(), "perm:falsch");
    assert_eq!(kind, ProblemKind::Key);
    assert!(detail.contains("nimmt diesen API-Schlüssel nicht an"), "{detail}");
    assert_eq!(problem(&mock.board(), " ").0, ProblemKind::Key);
    assert_eq!(problem(&mock.board(), "perm:mit leerzeichen").0, ProblemKind::Key);

    mock.fail(403, "", r#"{"error":"Forbidden","error_description":"Kein Zugriff"}"#);
    let (kind, detail) = problem(&mock.board(), KEY);
    assert_eq!(kind, ProblemKind::Key);
    assert!(detail.contains("Fehler 403: Kein Zugriff"), "{detail}");
}

#[test]
fn unterscheidet_voruebergehende_und_bleibende_fehler() {
    let mock = Mock::start();
    let missing = mock.board().replace("12-3", "12-4");
    let (kind, detail) = problem(&missing, KEY);
    assert_eq!(kind, ProblemKind::Other);
    assert!(detail.contains("gibt es nicht"), "{detail}");

    mock.fail(503, "", "");
    let (kind, detail) = problem(&mock.board(), KEY);
    assert_eq!(kind, ProblemKind::Offline);
    assert!(detail.contains("Fehler 503"), "{detail}");

    mock.fail(200, "", "<!DOCTYPE html><title>Anmeldung</title>");
    let (kind, detail) = problem(&mock.board(), KEY);
    assert_eq!(kind, ProblemKind::Other);
    assert!(detail.contains("Webseite"), "{detail}");

    // Ein Anschluss, an dem niemand mehr lauscht
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let (kind, detail) = problem(&format!("http://{free}/agiles/1-2"), KEY);
    assert_eq!(kind, ProblemKind::Offline, "{detail}");
}

#[test]
fn schickt_den_schluessel_nicht_an_einen_anderen_rechner() {
    let (mock, other) = (Mock::start(), Mock::start());
    let other_host = other.host.replace("127.0.0.1", "localhost");
    mock.fail(302, &format!("Location: http://{other_host}/api/agiles/12-3\r\n"), "");
    let (kind, detail) = problem(&mock.board(), KEY);
    assert_eq!(kind, ProblemKind::Other);
    assert_eq!(detail, format!("{} leitet auf {other_host} weiter. Trage bitte diese Adresse ein.", mock.host));
    assert_eq!(other.state().seen, ["GET /api/agiles/12-3 "]);
}
