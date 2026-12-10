//! Ein nachgebautes YouTrack für die Tests. Es beantwortet dieselben Adressen wie das echte.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use serde_json::{Value, json};

pub const KEY: &str = "perm:test-schluessel";

pub struct State {
    pub agile: Value,
    pub issues: Vec<Value>,
    /// Antwortet auf alles so: Status, Kopfzeile, Inhalt
    pub instead: Option<(u16, String, String)>,
    /// Was angekommen ist: „GET /api/… Bearer …“
    pub seen: Vec<String>,
}

#[derive(Clone)]
pub struct Mock {
    pub host: String,
    state: Arc<Mutex<State>>,
}

impl Mock {
    pub fn start() -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let state = State { agile: agile(), issues: issues(), instead: None, seen: Vec::new() };
        let mock = Mock { host, state: Arc::new(Mutex::new(state)) };
        let server = mock.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let server = server.clone();
                thread::spawn(move || server.answer(stream));
            }
        });
        mock
    }

    pub fn board(&self) -> String {
        format!("http://{}/agiles/12-3/current", self.host)
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn fail(&self, status: u16, header: &str, body: &str) {
        self.state().instead = Some((status, header.into(), body.into()));
    }

    fn answer(&self, mut stream: TcpStream) -> Option<()> {
        let mut lines = BufReader::new(stream.try_clone().ok()?).lines().map_while(Result::ok);
        let request = lines.next()?;
        let mut key = String::new();
        for line in lines.by_ref().take_while(|line| !line.is_empty()) {
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("authorization")
            {
                key = value.trim().into();
            }
        }
        let path = request.split(' ').nth(1)?.split('?').next()?.to_string();

        let (status, header, body) = {
            let mut state = self.state();
            state.seen.push(format!("{} {path} {key}", request.split(' ').next()?));
            let found = |value: &Value| (200, String::new(), value.to_string());
            let error = |status, text: &str| (status, String::new(), json!({ "error": "x", "error_description": text }).to_string());
            match path.as_str() {
                _ if state.instead.is_some() => state.instead.clone()?,
                _ if key != format!("Bearer {KEY}") => error(401, "Invalid token"),
                "/api/users/me" => found(&json!({ "login": "alex", "fullName": "Alex Beispiel" })),
                "/api/agiles/12-3" => found(&state.agile),
                "/api/agiles/12-3/sprints/current" => found(&json!({ "issues": state.issues })),
                _ => error(404, "Entity not found"),
            }
        };
        let reason = if status == 200 { "OK" } else { "Fehler" };
        write!(
            stream,
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .ok()
    }
}

fn agile() -> Value {
    let column = |ordinal: i32, name: &str, values: &[&str], resolved: bool| {
        let values: Vec<_> = values.iter().map(|name| json!({ "name": name })).collect();
        json!({ "ordinal": ordinal, "presentation": name, "isResolved": resolved, "fieldValues": values })
    };
    json!({
        "name": "Web-Team",
        "estimationField": { "name": "Estimation", "localizedName": "Schätzung" },
        "columnSettings": {
            "field": { "name": "State" },
            "columns": [
                column(3, "Fertig", &["Fixed"], true),
                column(0, "Offen", &["Open"], false),
                column(1, "In Arbeit", &["In Progress"], false),
                column(2, "Review", &["Review"], false),
            ],
        },
    })
}

/// Ein Ticket, wie YouTrack es liefert. `minutes` ist die Schätzung.
pub fn issue(id: &str, title: &str, state: &str, priority: &str, minutes: Option<i64>) -> Value {
    let field = |name: &str, value: Value| json!({ "name": name, "projectCustomField": { "field": { "name": name } }, "value": value });
    json!({
        "idReadable": id,
        "summary": title,
        "resolved": if state == "Fixed" { json!(1_766_145_600_000_i64) } else { Value::Null },
        "customFields": [
            field("State", json!({ "name": state })),
            field("Priority", json!({ "name": priority })),
            field("Estimation", minutes.map_or(Value::Null, |m| json!({ "minutes": m, "presentation": "" }))),
            field("Spent time", Value::Null),
        ],
    })
}

fn issues() -> Vec<Value> {
    vec![
        issue("WEB-101", "Anmeldung schlägt mit Umlauten fehl", "In Progress", "Critical", Some(120)),
        issue("WEB-102", "Export als CSV anbieten", "Open", "Major", Some(90)),
        issue("WEB-103", "Texte der Startseite überarbeiten", "Open", "Normal", None),
        issue("WEB-104", "Suche findet keine Teilwörter", "Review", "Normal", Some(60)),
        issue("WEB-105", "Alte Schnittstelle abschalten", "Fixed", "Minor", Some(240)),
    ]
}
