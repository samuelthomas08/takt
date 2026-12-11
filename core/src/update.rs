//! Updates: fragt bei GitHub nach der neuesten Veröffentlichung und lädt deren Setup herunter.
//! Gesendet wird dabei nichts außer der Anfrage selbst.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Die Veröffentlichungen von Takt
pub const API: &str = "https://api.github.com/repos/samuelthomas08/takt";
/// Nur von hier lädt Takt ein Setup, egal was die Antwort sonst nennt.
const DOWNLOADS: &str = "https://github.com/samuelthomas08/takt/releases/download/";
const MAX_SETUP: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Ohne das „v“ davor: „2.1.0“
    pub version: String,
    /// Was sich geändert hat, so wie es bei der Veröffentlichung steht
    pub notes: String,
    /// Die Seite der Veröffentlichung, zum Nachlesen
    pub page: String,
    pub setup: Option<Asset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Prüfsumme, wie GitHub sie nennt
    pub sha256: Option<String>,
}

fn numbers(version: &str) -> [u32; 3] {
    let mut parts = version.trim().trim_start_matches(['v', 'V']).split('.').map(|part| {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap_or(0)
    });
    [parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0)]
}

/// Ist `found` neuer als `current`? „v2.1.0“ gegen „2.0.3“
pub fn newer(found: &str, current: &str) -> bool {
    numbers(found) > numbers(current)
}

/// Woher ein Setup kommen darf: bei der echten Adresse nur von GitHub, im Test vom nachgebauten Server.
fn allowed(api: &str) -> String {
    if api == API {
        return DOWNLOADS.into();
    }
    let end = api.find("://").map_or(0, |at| at + 3);
    let host = api[end..].split('/').next().unwrap_or_default();
    format!("{}{host}/", &api[..end])
}

/// Liest die Antwort von GitHub. Entwürfe und Vorabfassungen gelten nicht.
pub fn parse(value: &Value, api: &str) -> Option<Release> {
    if value["draft"].as_bool() == Some(true) || value["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let version = value["tag_name"].as_str()?.trim().trim_start_matches(['v', 'V']).to_string();
    let from = allowed(api);
    let asset = |asset: &Value| -> Option<Asset> {
        let (name, url) = (asset["name"].as_str()?, asset["browser_download_url"].as_str()?);
        let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c));
        if !(name.starts_with("Takt-Setup") && name.ends_with(".exe") && plain && url.starts_with(&from)) {
            return None;
        }
        let sha256 = asset["digest"].as_str().and_then(|digest| digest.strip_prefix("sha256:")).map(str::to_lowercase);
        Some(Asset { name: name.into(), url: url.into(), size: asset["size"].as_u64().unwrap_or(0), sha256 })
    };
    Some(Release {
        version,
        notes: value["body"].as_str().unwrap_or_default().replace("\r\n", "\n").trim().to_string(),
        page: value["html_url"].as_str().unwrap_or_default().to_string(),
        setup: value["assets"].as_array().and_then(|assets| assets.iter().find_map(asset)),
    })
}

fn agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent("Takt")
        // Der Zertifikatsspeicher von Windows kennt auch die Zertifikate der Firma.
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// Die neueste Veröffentlichung. `None`, wenn es noch keine gibt.
pub fn latest(api: &str) -> Result<Option<Release>, String> {
    let unreachable = |error: ureq::Error| format!("GitHub ist gerade nicht erreichbar ({error}).");
    let mut response = agent(Duration::from_secs(30))
        .get(format!("{api}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(unreachable)?;
    match response.status().as_u16() {
        200 => {
            let body = response.body_mut().with_config().limit(4 * 1024 * 1024).read_to_string().map_err(unreachable)?;
            let value: Value = serde_json::from_str(&body).map_err(|_| "Die Antwort von GitHub war nicht lesbar.".to_string())?;
            Ok(parse(&value, api))
        }
        404 => Ok(None),
        403 | 429 => Err("GitHub nimmt gerade keine Anfragen mehr an. Versuch es in einer Stunde noch einmal.".into()),
        status => Err(format!("GitHub antwortet mit Fehler {status}.")),
    }
}

/// Lädt das Setup in den Ordner und prüft Größe und Prüfsumme. `progress` erfährt, wie viele Bytes schon da sind.
pub fn download(asset: &Asset, folder: &Path, progress: &dyn Fn(u64)) -> Result<PathBuf, String> {
    let failed = |what: &dyn std::fmt::Display| format!("Das Update ließ sich nicht laden ({what}).");
    fs::create_dir_all(folder).map_err(|error| failed(&error))?;
    let (part, done) = (folder.join(format!("{}.teil", asset.name)), folder.join(&asset.name));
    let mut response = agent(Duration::from_secs(600)).get(&asset.url).call().map_err(|error| failed(&error))?;
    if response.status().as_u16() != 200 {
        return Err(failed(&format!("Fehler {}", response.status().as_u16())));
    }
    let mut reader = response.body_mut().with_config().limit(MAX_SETUP).reader();
    let mut file = File::create(&part).map_err(|error| failed(&error))?;
    let (mut hash, mut loaded, mut buffer) = (Sha256::new(), 0u64, vec![0u8; 64 * 1024]);
    loop {
        let count = reader.read(&mut buffer).map_err(|error| failed(&error))?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count]).map_err(|error| failed(&error))?;
        hash.update(&buffer[..count]);
        loaded += count as u64;
        progress(loaded);
    }
    drop(file);
    let sum: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    let intact = (asset.size == 0 || asset.size == loaded) && asset.sha256.as_ref().is_none_or(|wanted| *wanted == sum);
    if !intact {
        let _ = fs::remove_file(&part);
        return Err("Das geladene Update ist beschädigt oder nicht das veröffentlichte. Es wurde verworfen.".into());
    }
    let _ = fs::remove_file(&done);
    fs::rename(&part, &done).map_err(|error| failed(&error))?;
    Ok(done)
}

/// Eine Zeile aus dem Text eines Release, so weit zerlegt, dass die Oberfläche sie ohne Markdown-Zeichen zeigen kann.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    /// Stücke der Zeile, `true` heißt fett
    pub parts: Vec<(String, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Heading,
    Item,
    Text,
}

/// Liest das wenige Markdown, das in einem Release steht: Überschriften, Aufzählungen, Fettes, Links und `Code`.
pub fn lines(notes: &str) -> Vec<Line> {
    notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (kind, rest) = if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                (LineKind::Item, rest)
            } else if line.starts_with('#') {
                (LineKind::Heading, line.trim_start_matches('#').trim_start())
            } else {
                (LineKind::Text, line)
            };
            let parts = plain(rest)
                .split("**")
                .enumerate()
                .filter(|(_, part)| !part.is_empty())
                .map(|(index, part)| (part.to_string(), index % 2 == 1))
                .collect();
            Line { kind, parts }
        })
        .collect()
}

/// Aus `[Text](Adresse)` wird der Text, Code verliert seine Striche.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let link =
            rest[open..].find("](").and_then(|middle| rest[open + middle..].find(')').map(|close| (open + middle, open + middle + close)));
        match link {
            Some((middle, close)) if !rest[open + 1..middle].contains('[') => {
                out.push_str(&rest[..open]);
                out.push_str(&rest[open + 1..middle]);
                rest = &rest[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    out.replace('`', "")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn vergleicht_versionen_als_zahlen() {
        assert!(newer("v2.1.0", "2.0.0"));
        assert!(newer("2.10.0", "2.9.4"));
        assert!(newer("3", "2.99.99"));
        assert!(!newer("v2.1.0", "2.1.0"));
        assert!(!newer("2.0.9", "2.1.0"));
        assert!(!newer("Unsinn", "2.1.0"));
    }

    #[test]
    fn liest_eine_veroeffentlichung_und_nimmt_nur_das_setup_von_github() {
        let asset = |name: &str, url: &str| json!({ "name": name, "browser_download_url": url, "size": 3, "digest": "sha256:ABC" });
        let release = |assets: Vec<Value>| json!({ "tag_name": "v2.1.0", "body": "Neu:\r\n- Updates\r\n", "html_url": "https://example.com/v2.1.0", "assets": assets });
        let good = format!("{DOWNLOADS}v2.1.0/Takt-Setup-2.1.0.exe");
        let found = parse(&release(vec![asset("Takt-2.1.0-windows-x64.zip", &good), asset("Takt-Setup-2.1.0.exe", &good)]), API).unwrap();
        assert_eq!((found.version.as_str(), found.notes.as_str()), ("2.1.0", "Neu:\n- Updates"));
        assert_eq!(
            found.setup,
            Some(Asset { name: "Takt-Setup-2.1.0.exe".into(), url: good.clone(), size: 3, sha256: Some("abc".into()) })
        );

        // Von woanders oder mit einem Pfad im Namen: kein Setup.
        let elsewhere = parse(&release(vec![asset("Takt-Setup-2.1.0.exe", "https://example.com/Takt-Setup-2.1.0.exe")]), API).unwrap();
        assert_eq!(elsewhere.setup, None);
        assert_eq!(parse(&release(vec![asset("Takt-Setup-..\\x.exe", &good)]), API).unwrap().setup, None);
        // Entwürfe gelten nicht.
        assert_eq!(parse(&json!({ "tag_name": "v9.0.0", "draft": true }), API), None);
    }

    #[test]
    fn liest_den_text_eines_release_ohne_markdown_zeichen() {
        let read = lines(
            "## Neu\n\n- **Termine im Plan.** Mehr auf [der Seite](https://example.com), siehe `Takt-Setup`.\nEin Satz [ohne Link.\n",
        );
        let part = |text: &str, bold| (text.to_string(), bold);
        assert_eq!(read[0], Line { kind: LineKind::Heading, parts: vec![part("Neu", false)] });
        assert_eq!(
            read[1],
            Line {
                kind: LineKind::Item,
                parts: vec![part("Termine im Plan.", true), part(" Mehr auf der Seite, siehe Takt-Setup.", false)]
            }
        );
        assert_eq!(read[2], Line { kind: LineKind::Text, parts: vec![part("Ein Satz [ohne Link.", false)] });
    }
}
