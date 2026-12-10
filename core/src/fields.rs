use crate::types::{Column, ColumnRole, Settings, Ticket};

/// Bekannte Feldnamen, wichtigste zuerst. Verglichen wird der ganze Name, nie ein Teil davon.
pub const ESTIMATE: &[&str] = &[
    "Estimation",
    "Schätzung",
    "Aufwandsschätzung",
    "Aufwandschätzung",
    "Zeitschätzung",
    "Geschätzter Aufwand",
    "Geschätzte Zeit",
    "Aufwand",
    "Estimate",
    "Estimated time",
    "Original estimation",
    "Ursprüngliche Schätzung",
];
pub const SPENT: &[&str] = &[
    "Spent time",
    "Aufgewendete Zeit",
    "Aufgewandte Zeit",
    "Verbrauchte Zeit",
    "Benötigte Zeit",
    "Erfasste Zeit",
    "Gebuchte Zeit",
    "Zeitaufwand",
];
pub const DUE: &[&str] = &["Due Date", "Due", "Fällig am", "Fälligkeitsdatum", "Fälligkeit", "Fällig", "Deadline", "Termin"];
pub const PRIORITY: &[&str] = &["Priority", "Priorität"];

/// Sind zwei Feld- oder Spaltennamen gleich, abgesehen von Groß- und Kleinschreibung?
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn has_word(text: &str, words: &[&str]) -> bool {
    let text = text.to_lowercase();
    words.iter().any(|word| text.contains(word))
}

/// Erste Einschätzung einer Spalte, in den Einstellungen änderbar.
pub fn guess_role(column: &str) -> ColumnRole {
    // Nur am Wortanfang, sonst gälte „Unresolved“ als erledigt.
    const DONE: &[&str] = &[
        "done",
        "fertig",
        "erledigt",
        "geschlossen",
        "closed",
        "fixed",
        "behoben",
        "gelöst",
        "resolved",
        "verified",
        "verifiziert",
        "abgenommen",
        "abgeschlossen",
        "released",
        "veröffentlicht",
        "archiv",
        "won't",
        "won’t",
        "duplicate",
        "duplikat",
        "obsolete",
        "verworfen",
    ];
    const ACTIVE: &[&str] = &["in progress", "in arbeit", "in bearbeitung", "doing", "develop", "entwicklung", "umsetzung", "wip"];
    let name = column.to_lowercase();
    if name.split_whitespace().any(|word| DONE.iter().any(|done| word.starts_with(done))) {
        ColumnRole::Skip
    } else if has_word(&name, ACTIVE) {
        ColumnRole::First
    } else {
        ColumnRole::Normal
    }
}

/// Was in den Einstellungen steht, sonst was YouTrack über die Spalte sagt, sonst ihr Name.
pub fn role_of(column: &Column, settings: &Settings) -> ColumnRole {
    match settings.column_roles.get(&column.name) {
        Some(role) => *role,
        None if column.resolved => ColumnRole::Skip,
        None => guess_role(&column.name),
    }
}

pub fn ticket_role(ticket: &Ticket, settings: &Settings) -> ColumnRole {
    ticket.column.as_ref().map_or(ColumnRole::Normal, |name| settings.column_roles.get(name).copied().unwrap_or_else(|| guess_role(name)))
}

/// 0 = Blocker … 5 = trivial, unbekannte Namen gelten als normal.
pub fn priority_rank(priority: Option<&str>) -> u8 {
    const RANKS: &[(u8, &[&str])] = &[
        (0, &["show", "block", "sofort", "notfall"]),
        (1, &["crit", "krit", "urgent", "dringend"]),
        (2, &["major", "high", "hoch", "wichtig"]),
        (4, &["minor", "low", "niedrig", "gering"]),
        (5, &["trivial", "kosmet"]),
    ];
    let name = priority.unwrap_or_default();
    RANKS.iter().find(|(_, words)| has_word(name, words)).map_or(3, |(rank, _)| *rank)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deutet_spalten_und_prioritaeten() {
        use ColumnRole::*;
        for (column, role) in [
            ("Fertig", Skip),
            ("Done", Skip),
            ("Solved, Verified, Completed", Skip),
            ("In Arbeit", First),
            ("In Progress", First),
            ("Backlog", Normal),
            ("Review", Normal),
            ("Unresolved", Normal),
        ] {
            assert_eq!(guess_role(column), role, "{column}");
        }
        let ranks = ["Show-stopper", "Critical", "Major", "Normal", "Minor", "Trivial"].map(|p| priority_rank(Some(p)));
        assert_eq!(ranks, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn haelt_sich_an_youtrack_und_die_eigene_wahl() {
        let closed = Column { name: "Abnahme".into(), resolved: true };
        let mut settings = Settings::default();
        assert_eq!(role_of(&closed, &settings), ColumnRole::Skip);
        settings.column_roles.insert("Abnahme".into(), ColumnRole::First);
        assert_eq!(role_of(&closed, &settings), ColumnRole::First);
    }
}
