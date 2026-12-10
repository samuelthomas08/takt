use crate::types::Minute;

/// Eine Textangabe wie „1d“ rechnet mit den Vorgaben von YouTrack: 8 Stunden am Tag, 5 Tage die Woche.
const DAY: f64 = 8.0 * 60.0;
const WEEK: f64 = 5.0 * DAY;

fn unit(name: &str) -> Option<f64> {
    Some(match name {
        "w" | "wk" | "wks" | "week" | "weeks" | "wo" | "woche" | "wochen" => WEEK,
        "d" | "day" | "days" | "t" | "tg" | "tag" | "tage" | "tagen" => DAY,
        "h" | "hr" | "hrs" | "hour" | "hours" | "st" | "std" | "stunde" | "stunden" => 60.0,
        "m" | "min" | "mins" | "minute" | "minutes" | "minuten" => 1.0,
        _ => return None,
    })
}

/// Liest eine Zeitangabe wie „1w 2d 3h 30m“ oder „2T 4Std“. YouTrack liefert Zeitfelder schon in
/// Minuten; das hier ist für Schätzfelder, die nur Text oder eine Zahl enthalten.
/// Eine Zahl ohne Einheit zählt als Stunden.
pub fn parse_duration(text: &str) -> Option<Minute> {
    let text = text.trim().to_lowercase().replace(',', ".");
    if let Ok(hours) = text.parse::<f64>() {
        return (hours.is_finite() && hours >= 0.0).then(|| (hours * 60.0).round() as Minute);
    }

    let mut total = 0.0;
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let (amount, after) = split(rest, |c| c.is_ascii_digit() || c == '.');
        let (name, after) = split(after.trim_start(), char::is_alphabetic);
        // Bleibt etwas übrig („5 story points“), ist es keine Zeitangabe.
        total += amount.parse::<f64>().ok()? * unit(name)?;
        rest = after.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    }
    (!text.is_empty()).then(|| total.round() as Minute)
}

fn split(text: &str, belongs: impl Fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(|c| !belongs(c)).unwrap_or(text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_zeitangaben() {
        for (text, minutes) in [
            ("2h", 120),
            ("1d 4h", 12 * 60),
            ("4w 2h", 4 * 5 * 480 + 120),
            ("2w 3d 2h 30m", 13 * 480 + 150),
            ("2T 3Std. 30Min", 2 * 480 + 210),
            ("2T3Std", 2 * 480 + 180),
            ("1 Woche 2 Tage", 7 * 480),
            ("1,5h", 90),
            ("45 Min.", 45),
            ("3", 180),
            ("0.5", 30),
        ] {
            assert_eq!(parse_duration(text), Some(minutes), "{text}");
        }
    }

    #[test]
    fn erkennt_was_keine_zeit_ist() {
        for text in ["?", "", "Keine Schätzung", "No estimation", "5 story points", "Sprint 12", "-3"] {
            assert_eq!(parse_duration(text), None, "{text}");
        }
    }
}
