//! Liest Board und Tickets über die REST-Schnittstelle von YouTrack. Es wird nur gelesen, nie geschrieben.

use std::fmt;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::config::{ConfigBuilder, RedirectAuthHeaders};
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::typestate::AgentScope;
use ureq::{Agent, ResponseExt};

use crate::fields::{DUE, ESTIMATE, PRIORITY, SPENT, same_name};
use crate::parse::parse_duration;
use crate::types::{Column, Minute, Ticket};

const TIMEOUT: Duration = Duration::from_secs(40);
const MAX_BODY: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// Der Schlüssel fehlt, ist ungültig oder darf zu wenig.
    Key,
    /// Geht vermutlich von selbst vorbei: kein Netz, VPN aus, YouTrack startet neu.
    Offline,
    /// Daran muss jemand etwas ändern, zum Beispiel die Adresse.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub kind: ProblemKind,
    pub detail: String,
}

impl Problem {
    pub fn new(kind: ProblemKind, detail: impl Into<String>) -> Problem {
        Problem { kind, detail: detail.into() }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

/// Die Adresse eines Boards, zerlegt: `https://youtrack.example.com/agiles/12-3/current`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    /// Adresse von YouTrack selbst, ohne Schrägstrich am Ende
    pub base: String,
    pub id: String,
    pub sprint: String,
}

impl Board {
    /// Nimmt auch Adressen ohne „https://“ oder ohne Sprint an.
    pub fn parse(address: &str) -> Result<Board, Problem> {
        let wrong = |detail: &str| Problem::new(ProblemKind::Other, detail);
        let address = address.trim();
        let full = if address.contains("://") { address.to_string() } else { format!("https://{address}") };
        let uri: Uri = full.parse().map_err(|_| wrong("Das ist keine gültige Adresse."))?;
        let (Some(scheme @ ("http" | "https")), Some(host)) = (uri.scheme_str(), uri.authority()) else {
            return Err(wrong("Das ist keine gültige Adresse."));
        };
        let (prefix, rest) =
            uri.path().split_once("/agiles/").ok_or_else(|| wrong("Die Adresse muss zu einem Board führen, also „/agiles/“ enthalten."))?;
        let mut parts = rest.split('/').filter(|part| !part.is_empty());
        let is_id = |part: &&str| part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let id = parts.next().filter(is_id).ok_or_else(|| wrong("In der Adresse fehlt die Nummer des Boards."))?;
        Ok(Board {
            base: format!("{scheme}://{host}{prefix}"),
            id: id.into(),
            sprint: parts.next().filter(is_id).unwrap_or("current").into(),
        })
    }

    pub fn address(&self) -> String {
        format!("{}/agiles/{}/{}", self.base, self.id, self.sprint)
    }

    pub fn ticket_url(&self, id: &str) -> String {
        format!("{}/issue/{id}", self.base)
    }

    /// Dort legt man in YouTrack einen API-Schlüssel an.
    pub fn key_page(&self) -> String {
        format!("{}/users/me?tab=account-security", self.base)
    }

    pub fn host(&self) -> &str {
        self.base.split_once("://").map_or(self.base.as_str(), |(_, rest)| rest)
    }

    /// Läuft dieses YouTrack auf dem eigenen Rechner? So eines gibt es nur zum Testen.
    pub fn is_local(&self) -> bool {
        let host = self.host().split('/').next().unwrap_or_default();
        let name = host.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())).map_or(host, |(name, _)| name);
        matches!(name, "localhost" | "127.0.0.1" | "[::1]")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Name des Boards
    pub name: String,
    pub columns: Vec<Column>,
    pub tickets: Vec<Ticket>,
}

// ── Anfragen ────────────────────────────────────────────────────────────────

/// Wie Takt einen Rechner fragt, egal ob YouTrack oder einen Kalender
pub(crate) fn config(host: &str) -> ConfigBuilder<AgentScope> {
    let config = Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent("Takt")
        // Der Zertifikatsspeicher von Windows kennt auch die Zertifikate der Firma.
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build());
    // Rechner im eigenen Netz wie „youtrack“ sind nie über den Proxy zu erreichen.
    let host = host.split(':').next().unwrap_or_default();
    if !host.contains('.') || host.parse::<std::net::Ipv4Addr>().is_ok() { config.proxy(None) } else { config }
}

pub struct Client {
    board: Board,
    agent: Agent,
    key: String,
}

impl Client {
    pub fn new(board: &Board, key: &str) -> Result<Client, Problem> {
        let key = key.trim();
        let key = key.strip_prefix("Bearer ").unwrap_or(key).trim();
        if key.is_empty() {
            return Err(Problem::new(ProblemKind::Key, "Es fehlt noch dein API-Schlüssel."));
        }
        if !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err(Problem::new(ProblemKind::Key, "So sieht kein API-Schlüssel aus. Er beginnt meist mit „perm:“."));
        }
        let config = config(board.host()).redirect_auth_headers(RedirectAuthHeaders::SameHost).accept("application/json");
        Ok(Client { board: board.clone(), agent: config.build().into(), key: key.into() })
    }

    fn get<T: DeserializeOwned>(&self, path: &str, fields: &str) -> Result<T, Problem> {
        let host = self.board.host();
        let mut response = self
            .agent
            .get(format!("{}/api/{path}", self.board.base))
            .query("fields", fields)
            .header("Authorization", format!("Bearer {}", self.key))
            .call()
            .map_err(|error| connection_problem(host, &error))?;

        let status = response.status().as_u16();
        let end = response.get_uri().authority().map(ToString::to_string).unwrap_or_default();
        let body = response.body_mut().with_config().limit(MAX_BODY).read_to_string().map_err(|error| connection_problem(host, &error))?;
        let reason = || {
            let error: Value = serde_json::from_str(&body).unwrap_or_default();
            let text = error["error_description"].as_str().or(error["error"].as_str()).unwrap_or_default();
            if text.is_empty() { format!("Fehler {status}") } else { format!("Fehler {status}: {text}") }
        };

        use ProblemKind::*;
        Err(match status {
            200 => match serde_json::from_str(&body) {
                Ok(value) => return Ok(value),
                Err(_) if body.trim_start().starts_with('<') => {
                    Problem::new(Other, format!("Unter {host} antwortet eine Webseite statt der YouTrack-Schnittstelle."))
                }
                Err(error) => Problem::new(Other, format!("Die Antwort von {host} war nicht lesbar ({error}).")),
            },
            // Beim Wechsel auf einen anderen Rechner wird der Schlüssel absichtlich nicht mitgeschickt.
            401 | 403 if !end.is_empty() && !end.eq_ignore_ascii_case(host) => {
                Problem::new(Other, format!("{host} leitet auf {end} weiter. Trage bitte diese Adresse ein."))
            }
            401 => Problem::new(Key, "YouTrack nimmt diesen API-Schlüssel nicht an. Vielleicht ist er abgelaufen oder unvollständig."),
            403 => Problem::new(Key, format!("Dein API-Schlüssel darf das nicht lesen ({}).", reason())),
            404 => Problem::new(Other, "Dieses Board gibt es nicht, oder du darfst es nicht sehen."),
            429 | 500.. => Problem::new(Offline, format!("{host} hat gerade ein Problem ({}).", reason())),
            _ => Problem::new(Other, format!("{host} meldet {}.", reason())),
        })
    }

    /// Name des Kontos, zu dem der Schlüssel gehört
    pub fn user(&self) -> Result<String, Problem> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        #[derive(Default)]
        struct User {
            login: String,
            full_name: Option<String>,
        }
        let user: User = self.get("users/me", "login,fullName")?;
        Ok(user.full_name.filter(|name| !name.trim().is_empty()).unwrap_or(user.login))
    }

    /// Liest Spalten und Tickets. `estimate_field` ist der Feldname aus den Einstellungen oder leer.
    pub fn read(&self, estimate_field: &str) -> Result<Snapshot, Problem> {
        let Board { id, sprint, .. } = &self.board;
        let agile: Agile = self.get(&format!("agiles/{id}"), AGILE_FIELDS)?;
        let sprint: Sprint = self.get(&format!("agiles/{id}/sprints/{sprint}"), &format!("issues({ISSUE_FIELDS})"))?;
        Ok(snapshot(agile, sprint.issues, estimate_field))
    }
}

pub(crate) fn connection_problem(host: &str, error: &ureq::Error) -> Problem {
    use ureq::Error::*;
    let offline = |detail: String| Problem::new(ProblemKind::Offline, detail);
    match error {
        NativeTls(reason) => Problem::new(
            ProblemKind::Other,
            format!("Windows vertraut dem Zertifikat von {host} nicht ({reason}). Eure IT kann es auf diesem PC hinterlegen."),
        ),
        Timeout(_) | BodyStalled => offline(format!("{host} antwortet nicht.")),
        HostNotFound => offline(format!("{host} ist nicht erreichbar. Ist das VPN an?")),
        ConnectionFailed | Io(_) | ConnectProxyFailed(_) => offline(format!("{host} ist nicht erreichbar ({error}).")),
        _ => Problem::new(ProblemKind::Other, format!("Die Abfrage bei {host} ist fehlgeschlagen ({error}).")),
    }
}

// ── Antworten ───────────────────────────────────────────────────────────────

const AGILE_FIELDS: &str = "name,estimationField(name,localizedName),columnSettings(field(name,localizedName),\
    columns(presentation,isResolved,ordinal,fieldValues(name,isResolved)))";
const ISSUE_FIELDS: &str = "idReadable,summary,resolved,created,customFields(name,projectCustomField(field(name,localizedName)),\
    value(name,localizedName,minutes,presentation,text))";

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Agile {
    name: Option<String>,
    estimation_field: Option<FieldName>,
    column_settings: Option<ColumnSettings>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ColumnSettings {
    field: Option<FieldName>,
    columns: Vec<AgileColumn>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct AgileColumn {
    presentation: Option<String>,
    is_resolved: Option<bool>,
    ordinal: i32,
    field_values: Vec<ColumnValue>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ColumnValue {
    name: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
struct FieldName {
    name: Option<String>,
    localized_name: Option<String>,
}

impl FieldName {
    fn is(&self, other: &str) -> bool {
        [&self.name, &self.localized_name].into_iter().flatten().any(|name| same_name(name, other))
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Sprint {
    issues: Vec<Issue>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Issue {
    id_readable: String,
    summary: Option<String>,
    resolved: Option<i64>,
    created: Option<i64>,
    custom_fields: Vec<IssueField>,
}

/// YouTrack nennt Zeitpunkte in Millisekunden seit 1970. Es zählt der Tag, der hier am PC dann war.
fn local_date(millis: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(millis).map(|time| time.with_timezone(&Local).date_naive())
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct IssueField {
    name: Option<String>,
    project_custom_field: Option<ProjectField>,
    value: Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ProjectField {
    field: Option<FieldName>,
}

impl IssueField {
    fn is(&self, name: &str) -> bool {
        self.name.as_ref().is_some_and(|own| same_name(own, name))
            || self.project_custom_field.as_ref().and_then(|p| p.field.as_ref()).is_some_and(|field| field.is(name))
    }

    /// Felder mit mehreren Werten kommen als Liste.
    fn values(&self) -> &[Value] {
        self.value.as_array().map_or(std::slice::from_ref(&self.value), Vec::as_slice)
    }

    fn text(&self) -> Option<String> {
        self.values().iter().find_map(|value| match value {
            Value::String(text) => Some(text.clone()),
            value => ["localizedName", "name", "presentation", "text"].iter().find_map(|key| value[key].as_str()).map(Into::into),
        })
    }

    /// Zeitfelder liefern Minuten. Andere Felder können trotzdem eine Zeit enthalten, etwa „2h“ oder eine Zahl in Stunden.
    fn minutes(&self) -> Option<Minute> {
        self.period().or_else(|| match self.values().first()? {
            Value::Number(hours) => Some((hours.as_f64()? * 60.0).round() as Minute),
            _ => parse_duration(&self.text()?),
        })
    }

    fn period(&self) -> Option<Minute> {
        self.value["minutes"].as_i64().and_then(|minutes| minutes.try_into().ok())
    }

    fn date(&self) -> Option<NaiveDate> {
        local_date(self.value.as_i64()?)
    }
}

impl Issue {
    /// Liest das erste der genannten Felder, das einen brauchbaren Wert hat.
    fn read<T>(&self, names: &[&str], value: impl Fn(&IssueField) -> Option<T>) -> Option<T> {
        names.iter().find_map(|name| self.custom_fields.iter().filter(|field| field.is(name)).find_map(&value))
    }

    fn estimate(&self, own: &str, board: Option<&FieldName>) -> Option<Minute> {
        if !own.trim().is_empty() {
            return self.read(&[own], IssueField::minutes);
        }
        // Das Schätzfeld des Boards können auch Story Points sein, daher zählt es nur als echtes Zeitfeld.
        let of_board = board.and_then(|field| field.name.as_deref()).and_then(|name| self.read(&[name], IssueField::period));
        of_board.or_else(|| self.read(ESTIMATE, IssueField::minutes))
    }
}

fn snapshot(agile: Agile, issues: Vec<Issue>, estimate_field: &str) -> Snapshot {
    let ColumnSettings { field, mut columns } = agile.column_settings.unwrap_or_default();
    columns.sort_by_key(|column| column.ordinal);
    // Mehrere Projekte bringen oft denselben Zustand mit. Dann hieße die Spalte „Offen, Offen“.
    let title = |column: &AgileColumn| {
        let given = column.presentation.as_deref().map(str::trim).filter(|text| !text.is_empty());
        let names: Vec<&str> =
            given.map_or_else(|| column.field_values.iter().map(|value| value.name.as_str()).collect(), |text| text.split(", ").collect());
        let mut once: Vec<&str> = Vec::new();
        for name in names {
            if !once.iter().any(|seen| same_name(seen, name)) {
                once.push(name.trim());
            }
        }
        once.join(", ")
    };
    let column_of = |issue: &Issue| {
        let field = field.as_ref()?.name.as_deref()?;
        issue.custom_fields.iter().filter(|f| f.is(field)).flat_map(IssueField::values).find_map(|value| {
            let name = value["name"].as_str().or(value.as_str())?;
            columns.iter().find(|column| column.field_values.iter().any(|v| same_name(&v.name, name))).map(title)
        })
    };

    let mut tickets: Vec<Ticket> = issues
        .iter()
        .filter(|issue| !issue.id_readable.is_empty())
        .map(|issue| Ticket {
            id: issue.id_readable.clone(),
            title: issue.summary.clone().unwrap_or_default().trim().into(),
            column: column_of(issue),
            resolved: issue.resolved.is_some(),
            resolved_on: issue.resolved.and_then(local_date),
            priority: issue.read(PRIORITY, IssueField::text),
            estimate: issue.estimate(estimate_field, agile.estimation_field.as_ref()),
            spent: issue.read(SPENT, IssueField::minutes),
            due: issue.read(DUE, IssueField::date),
            board_index: 0,
            created: issue.created.and_then(local_date),
        })
        .collect();
    // Was in keiner Spalte steht, zeigt auch YouTrack nicht auf dem Board.
    if tickets.iter().any(|ticket| ticket.column.is_some()) {
        tickets.retain(|ticket| ticket.column.is_some());
    }
    for (index, ticket) in tickets.iter_mut().enumerate() {
        ticket.board_index = index;
    }

    let columns = columns
        .iter()
        .map(|column| Column { name: title(column), resolved: column.is_resolved.unwrap_or(false) })
        .filter(|column| !column.name.is_empty())
        .collect();
    Snapshot { name: agile.name.unwrap_or_default(), columns, tickets }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn zerlegt_die_adresse_des_boards() {
        let board = |base: &str, id: &str, sprint: &str| Ok(Board { base: base.into(), id: id.into(), sprint: sprint.into() });
        for (address, expected) in [
            ("https://youtrack/agiles/12-3/current", board("https://youtrack", "12-3", "current")),
            (" youtrack/agiles/12-3 ", board("https://youtrack", "12-3", "current")),
            ("http://localhost:8080/agiles/1-2/3-4?query=x#y", board("http://localhost:8080", "1-2", "3-4")),
            ("https://firma.myjetbrains.com/youtrack/agiles/12-3/", board("https://firma.myjetbrains.com/youtrack", "12-3", "current")),
        ] {
            assert_eq!(Board::parse(address), expected, "{address}");
        }
        for address in ["", "https://youtrack", "https://youtrack/issues/ABC-1", "https://youtrack/agiles/", "ftp://youtrack/agiles/1-2"] {
            assert!(Board::parse(address).is_err(), "{address}");
        }
        assert_eq!(Board::parse("youtrack/agiles/12-3").unwrap().ticket_url("WEB-7"), "https://youtrack/issue/WEB-7");
        let local = |address: &str| Board::parse(address).unwrap().is_local();
        assert!(
            local("http://127.0.0.1:8123/agiles/1-2") && local("http://localhost/yt/agiles/1-2") && local("http://[::1]:80/agiles/1-2")
        );
        assert!(!local("https://youtrack/agiles/12-3") && !local("https://localhost.example.com/agiles/1-2"));
    }

    fn field(name: &str, value: Value) -> Value {
        json!({ "name": name, "projectCustomField": { "field": { "name": name } }, "value": value })
    }

    fn read_with(agile: Value, issues: Value, estimate_field: &str) -> Snapshot {
        snapshot(serde_json::from_value(agile).unwrap(), serde_json::from_value(issues).unwrap(), estimate_field)
    }

    fn agile() -> Value {
        json!({
            "name": "Web",
            "estimationField": { "name": "Estimation" },
            "columnSettings": {
                "field": { "name": "State" },
                "columns": [
                    { "ordinal": 2, "presentation": "Fertig", "isResolved": true, "fieldValues": [{ "name": "Fixed" }, { "name": "Verified" }] },
                    { "ordinal": 0, "presentation": "Offen, Neu, Offen", "isResolved": false, "fieldValues": [{ "name": "Open" }, { "name": "Submitted" }] },
                    { "ordinal": 1, "presentation": null, "isResolved": false, "fieldValues": [{ "name": "In Progress" }] },
                ],
            },
        })
    }

    #[test]
    fn liest_spalten_und_tickets() {
        let issues = json!([
            {
                "idReadable": "WEB-7", "summary": " Suche ", "resolved": null, "created": 1764417600000_i64,
                "customFields": [
                    field("State", json!({ "name": "In Progress", "localizedName": "In Arbeit" })),
                    field("Priority", json!({ "name": "Critical", "localizedName": "Kritisch" })),
                    field("Estimation", json!({ "minutes": 150, "presentation": "2h 30m" })),
                    field("Spent time", json!({ "minutes": 45, "presentation": "45m" })),
                    field("Due Date", json!(1766145600000_i64)),
                    field("Assignee", json!([{ "name": "Alex" }])),
                ],
            },
            { "idReadable": "WEB-8", "summary": "Export", "resolved": 1766145600000_i64, "customFields": [field("State", json!({ "name": "Verified" }))] },
            { "idReadable": "WEB-9", "summary": "Unsichtbar", "customFields": [field("State", json!({ "name": "Duplicate" }))] },
        ]);
        let board = read_with(agile(), issues, "");
        let columns: Vec<_> = board.columns.iter().map(|c| (c.name.as_str(), c.resolved)).collect();
        assert_eq!(columns, [("Offen, Neu", false), ("In Progress", false), ("Fertig", true)]);
        assert_eq!(
            board.tickets,
            [
                Ticket {
                    id: "WEB-7".into(),
                    title: "Suche".into(),
                    column: Some("In Progress".into()),
                    resolved: false,
                    resolved_on: None,
                    priority: Some("Kritisch".into()),
                    estimate: Some(150),
                    spent: Some(45),
                    due: NaiveDate::from_ymd_opt(2025, 12, 19),
                    board_index: 0,
                    created: NaiveDate::from_ymd_opt(2025, 11, 29),
                },
                Ticket {
                    id: "WEB-8".into(),
                    title: "Export".into(),
                    column: Some("Fertig".into()),
                    resolved: true,
                    // Der Zeitstempel liegt am Mittag, der Tag stimmt also in jeder Zeitzone bis auf die äußersten.
                    resolved_on: NaiveDate::from_ymd_opt(2025, 12, 19),
                    board_index: 1,
                    ..Ticket::default()
                },
            ]
        );
    }

    #[test]
    fn findet_die_schaetzung_auch_in_anderen_feldern() {
        let estimate = |fields: Value, own: &str, of_board: &str| {
            let agile = json!({ "estimationField": { "name": of_board } });
            read_with(agile, json!([{ "idReadable": "A-1", "customFields": fields }]), own).tickets[0].estimate
        };
        // Story Points sind keine Zeit, auch wenn das Board damit schätzt.
        let points = json!([field("Story points", json!(5)), field("Original estimation", json!({ "minutes": 240 }))]);
        assert_eq!(estimate(points.clone(), "", "Story points"), Some(240));
        assert_eq!(estimate(points, "story POINTS", ""), Some(300), "außer man will es so");
        assert_eq!(estimate(json!([field("Größe", json!({ "minutes": 60 }))]), "", "Größe"), Some(60));
        assert_eq!(estimate(json!([field("Schätzung", json!({ "name": "1d 4h" }))]), "", "x"), Some(720));
        assert_eq!(estimate(json!([field("Estimation", json!(1.5))]), "", "x"), Some(90));
        assert_eq!(estimate(json!([field("Estimation", Value::Null)]), "", "Estimation"), None);

        // Der übersetzte Name zählt genauso.
        let localized = json!([{ "name": "Estimation", "projectCustomField": { "field": { "name": "Estimation", "localizedName": "Dauer" } }, "value": { "minutes": 30 } }]);
        assert_eq!(estimate(localized, "Dauer", ""), Some(30));
    }

    #[test]
    fn behaelt_alles_wenn_die_spalten_nicht_erkennbar_sind() {
        let board = read_with(json!({ "name": "Leer" }), json!([{ "idReadable": "A-1", "summary": "Eins" }]), "");
        assert_eq!(board.columns, []);
        assert_eq!((board.tickets.len(), board.tickets[0].column.as_deref()), (1, None));
    }
}
