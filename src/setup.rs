//! Einrichten, Aktualisieren und Entfernen. Takt richtet sich selbst ein: `Takt-Setup.exe` packt nur aus und startet
//! dieses Programm mit `--einrichten`, damit das Einrichten so aussieht wie die App.
//!
//! Eingerichtet wird nur für die angemeldete Person, ohne Adminrechte: das Programm unter `%LOCALAPPDATA%\Programs\Takt`,
//! eine Verknüpfung im Startmenü und ein Eintrag unter „Installierte Apps“.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use std::{env, fs, thread};

use takt_core::youtrack::Board;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::{badge, files, system};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const EXE: &str = "Takt.exe";
const LOADER: &str = "WebView2Loader.dll";
/// Der Vorgänger, falls er sich beim Aktualisieren nicht gleich ersetzen ließ
const OLD_EXE: &str = "Takt.alt.exe";
const LINK: &str = "Takt.lnk";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Takt";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Install,
    /// Aus der App heraus: ohne Fragen ersetzen und Takt wieder starten
    Update,
    Remove,
}

/// Was dieser Start tun soll und wo
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub kind: Kind,
    /// Der Ordner des Programms
    pub target: PathBuf,
    /// Gehört zum Ziel ein Eintrag bei Windows samt Verknüpfungen? Bei einer Kopie in irgendeinem Ordner nicht.
    pub registered: bool,
    /// Die Version, die schon eingerichtet ist
    pub installed: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub autostart: bool,
    pub desktop: bool,
    /// Beim Entfernen: Einstellungen und gestoppte Zeiten behalten
    pub keep_data: bool,
}

static JOB: OnceLock<Job> = OnceLock::new();
/// Was gerade geschieht, für die Zeile unter dem Balken
static STEP: Mutex<&'static str> = Mutex::new("");

pub fn job() -> &'static Job {
    JOB.get().expect("nur beim Einrichten gefragt")
}

pub fn step() -> &'static str {
    *STEP.lock().unwrap()
}

fn say(step: &'static str) {
    *STEP.lock().unwrap() = step;
}

/// Zum Testen landet alles in einem eigenen Ordner, und Windows erfährt nichts davon: `TAKT_SETUP=<Ordner>`.
fn test_root() -> Option<PathBuf> {
    if cfg!(debug_assertions) { env::var_os("TAKT_SETUP").filter(|value| !value.is_empty()).map(PathBuf::from) } else { None }
}

/// Ein Ordner, den Windows kennt, etwa der Desktop. Er kann umgeleitet sein, zum Beispiel nach OneDrive.
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let mut text = std::ptr::null_mut();
    // SAFETY: Windows füllt `text` mit einem nullterminierten Text, den wir danach wieder freigeben.
    unsafe {
        let found = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut text) >= 0 && !text.is_null();
        let path = found.then(|| {
            let length = (0..).take_while(|&i| *text.add(i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, length)))
        });
        CoTaskMemFree(text.cast());
        path
    }
}

fn start_menu() -> Option<PathBuf> {
    test_root().map(|root| root.join("Startmenü")).or_else(|| known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Programs))
}

fn desktop() -> Option<PathBuf> {
    test_root().map(|root| root.join("Desktop")).or_else(|| known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop))
}

fn default_target() -> PathBuf {
    if let Some(root) = test_root() {
        return root.join("Programm");
    }
    let programs = known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_UserProgramFiles);
    let fallback = || env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Programs");
    programs.unwrap_or_else(fallback).join("Takt")
}

/// Wo Takt laut Windows eingerichtet ist, und in welcher Version
fn registered() -> Option<(PathBuf, String)> {
    if let Some(root) = test_root() {
        let version = fs::read_to_string(root.join("Programm").join("version.txt")).ok()?;
        return Some((root.join("Programm"), version));
    }
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL).ok()?;
    let folder: String = key.get_value("InstallLocation").ok()?;
    Some((PathBuf::from(folder), key.get_value("DisplayVersion").unwrap_or_default()))
}

fn same(a: &Path, b: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase().replace('/', "\\");
    plain(a) == plain(b)
}

/// Wohin ein Update aus der App heraus gehört: dorthin, wo sie gerade läuft.
pub fn update_target() -> PathBuf {
    test_root().map_or_else(here, |root| root.join("Programm"))
}

/// Der Ordner, aus dem dieses Programm gerade läuft. Beim Einrichten liegen dort die frischen Dateien.
pub fn here() -> PathBuf {
    env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// Liest die Aufrufzeile. `None` heißt: ganz normal als Takt starten.
pub fn from_args() -> Option<&'static Job> {
    let args: Vec<String> = env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    let given = args.iter().position(|arg| arg == "--ziel").and_then(|at| args.get(at + 1)).map(PathBuf::from);
    let kind = match (has("--einrichten"), has("--aktualisieren"), has("--entfernen")) {
        (_, _, true) => Kind::Remove,
        (true, true, _) => Kind::Update,
        (true, ..) => Kind::Install,
        _ => return None,
    };
    let known = registered();
    let target = match kind {
        Kind::Install => known.as_ref().map_or_else(default_target, |(folder, _)| folder.clone()),
        Kind::Update => given.or_else(|| known.as_ref().map(|(folder, _)| folder.clone())).unwrap_or_else(default_target),
        Kind::Remove => match given {
            Some(target) => target,
            // Ein laufendes Programm kann sich nicht selbst löschen: Eine Kopie im Temp-Ordner übernimmt.
            None => return hand_over_removal(),
        },
    };
    let registered = kind == Kind::Install || known.as_ref().is_some_and(|(folder, _)| same(folder, &target));
    let installed = known.filter(|(folder, _)| same(folder, &target)).map(|(_, version)| version).filter(|version| !version.is_empty());
    Some(JOB.get_or_init(|| Job { kind, target, registered, installed }))
}

fn hand_over_removal() -> Option<&'static Job> {
    let from = here();
    let copy = env::temp_dir().join(format!("Takt-Entfernen-{}", std::process::id()));
    let copied = fs::create_dir_all(&copy).is_ok() && [EXE, LOADER].iter().all(|name| fs::copy(from.join(name), copy.join(name)).is_ok());
    if copied {
        let _ = Command::new(copy.join(EXE)).arg("--entfernen").arg("--ziel").arg(&from).current_dir(&copy).spawn();
    }
    std::process::exit(0)
}

/// Zwischenspeicher der Browseransicht fürs Einrichten: neben dem ausgepackten Programm, damit er mit ihm verschwindet.
pub fn webview_folder() -> PathBuf {
    system::test_folder().unwrap_or_else(here).join("webview-einrichten")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Bittet ein laufendes Takt, sich zu beenden, und wartet, bis sein Programm frei ist.
fn close_running(target: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE, WM_COMMAND};

    // Im Test bleibt das echte Takt in Ruhe.
    if test_root().is_none() {
        // SAFETY: Die Texte sind nullterminiert und leben bis zum Ende. Windows prüft die Fenster selbst.
        unsafe {
            let display = FindWindowW(wide(badge::CLASS).as_ptr(), std::ptr::null());
            let window = FindWindowW(wide(system::WINDOW_CLASS).as_ptr(), std::ptr::null());
            if !display.is_null() {
                PostMessageW(display, WM_COMMAND, badge::QUIT, 0);
            } else if !window.is_null() {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
    }
    let exe = target.join(EXE);
    let free = || !exe.exists() || fs::OpenOptions::new().write(true).open(&exe).is_ok();
    for _ in 0..80 {
        if free() {
            return Ok(());
        }
        say("Wartet, bis Takt beendet ist");
        thread::sleep(Duration::from_millis(250));
    }
    Err("Takt läuft noch und ließ sich nicht beenden. Beende es mit einem Rechtsklick auf die kleine Anzeige und versuch es noch einmal."
        .into())
}

fn copy_with_patience(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = Ok(());
    for _ in 0..8 {
        last = fs::copy(from, to).map(drop);
        if last.is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    last
}

fn copy_program(target: &Path) -> Result<(), String> {
    let from = here();
    if same(&from, target) {
        return Ok(());
    }
    fs::create_dir_all(target).map_err(|error| format!("Der Ordner {} ließ sich nicht anlegen ({error}).", target.display()))?;
    let _ = fs::remove_file(target.join(OLD_EXE));
    for name in [LOADER, EXE] {
        let (source, place) = (from.join(name), target.join(name));
        if copy_with_patience(&source, &place).is_err() {
            // Was noch festgehalten wird, lässt sich meist trotzdem umbenennen.
            let aside = if name == EXE { target.join(OLD_EXE) } else { target.join(format!("{name}.alt")) };
            let _ = fs::remove_file(&aside);
            let moved = fs::rename(&place, &aside).is_ok();
            let copied = if moved { fs::copy(&source, &place).map(drop) } else { copy_with_patience(&source, &place) };
            copied.map_err(|error| format!("{name} ließ sich nicht nach {} kopieren ({error}).", target.display()))?;
        }
    }
    Ok(())
}

fn link(folder: Option<PathBuf>, target: &Path) -> Result<(), String> {
    let folder = folder.ok_or("Der Ordner für die Verknüpfung ließ sich nicht finden.")?;
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let mut link =
        mslnk::ShellLink::new(target.join(EXE)).map_err(|error| format!("Die Verknüpfung ließ sich nicht anlegen ({error})."))?;
    link.set_working_dir(Some(target.display().to_string()));
    link.set_name(Some("Takt: stoppt mit, woran du arbeitest".into()));
    link.create_lnk(folder.join(LINK)).map_err(|error| format!("Die Verknüpfung ließ sich nicht anlegen ({error})."))
}

fn unlink(folder: Option<PathBuf>) {
    if let Some(folder) = folder {
        let _ = fs::remove_file(folder.join(LINK));
    }
}

fn quoted(target: &Path) -> String {
    format!("\"{}\"", target.join(EXE).display())
}

fn register(target: &Path) -> Result<(), String> {
    if let Some(root) = test_root() {
        return fs::write(root.join("Programm").join("version.txt"), VERSION).map_err(|error| error.to_string());
    }
    let write = || -> std::io::Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL)?;
        let size = [EXE, LOADER].iter().filter_map(|name| fs::metadata(target.join(name)).ok()).map(|file| file.len()).sum::<u64>();
        key.set_value("DisplayName", &"Takt")?;
        key.set_value("DisplayVersion", &VERSION)?;
        key.set_value("Publisher", &"Samuel Thomas")?;
        key.set_value("InstallLocation", &target.display().to_string())?;
        key.set_value("DisplayIcon", &target.join(EXE).display().to_string())?;
        key.set_value("UninstallString", &format!("{} --entfernen", quoted(target)))?;
        key.set_value("URLInfoAbout", &env!("CARGO_PKG_REPOSITORY"))?;
        key.set_value("EstimatedSize", &((size / 1024) as u32))?;
        key.set_value("NoModify", &1u32)?;
        key.set_value("NoRepair", &1u32)
    };
    write().map_err(|error| format!("Der Eintrag bei Windows ließ sich nicht schreiben ({error})."))
}

/// Startet Takt mit Windows? Gemeint ist der Eintrag, der auf dieses Ziel zeigt.
pub fn autostart(target: &Path) -> bool {
    let entry = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|run| run.get_value::<String, _>("Takt"));
    test_root().is_none() && entry.is_ok_and(|command| command.eq_ignore_ascii_case(&quoted(target)))
}

fn set_autostart(target: &Path, on: bool) {
    if test_root().is_some() {
        return;
    }
    if let Ok((run, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN) {
        let _ = if on {
            run.set_value("Takt", &quoted(target))
        } else if autostart(target) {
            run.delete_value("Takt")
        } else {
            // Zeigt der Eintrag auf ein anderes Takt, etwa eine Kopie in einem eigenen Ordner, bleibt er.
            Ok(())
        };
    }
}

/// Richtet Takt ein oder ersetzt das eingerichtete durch dieses.
pub fn install(job: &Job, options: Options) -> Result<(), String> {
    say("Bereitet vor");
    close_running(&job.target)?;
    say("Kopiert das Programm");
    copy_program(&job.target)?;
    if job.registered {
        say("Trägt Takt bei Windows ein");
        link(start_menu(), &job.target)?;
        register(&job.target)?;
        if job.kind == Kind::Install {
            if options.desktop {
                link(desktop(), &job.target)?;
            }
            set_autostart(&job.target, options.autostart);
        }
    }
    say("Schließt ab");
    Ok(())
}

/// Entfernt, was das Einrichten angelegt hat. Gelöscht werden nur Dateien, die von Takt stammen.
pub fn remove(job: &Job, options: Options) -> Result<(), String> {
    say("Beendet Takt");
    close_running(&job.target)?;
    say("Entfernt Verknüpfungen und Eintrag");
    unlink(start_menu());
    unlink(desktop());
    set_autostart(&job.target, false);
    if test_root().is_none() {
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL);
    }
    if !options.keep_data {
        say("Löscht Einstellungen und gestoppte Zeiten");
        // Der Schlüssel liegt nicht im Ordner, sondern im Tresor von Windows.
        if let Some(board) = files::load_state().and_then(|saved| Board::parse(&saved.settings.board_url).ok()) {
            let _ = files::save_key(&board, "");
        }
        let _ = fs::remove_dir_all(system::data_folder());
    }
    say("Entfernt das Programm");
    if system::test_folder().is_none() {
        let _ = fs::remove_dir_all(system::webview_folder());
    }
    for name in [EXE, OLD_EXE, LOADER, "version.txt"] {
        let file = job.target.join(name);
        if file.exists() {
            fs::remove_file(&file).map_err(|error| format!("{name} ließ sich nicht löschen ({error})."))?;
        }
    }
    // Nur wenn er leer ist: Wer eigene Dateien dazugelegt hat, behält sie.
    let _ = fs::remove_dir(&job.target);
    say("Schließt ab");
    Ok(())
}

/// Startet das eingerichtete Takt.
pub fn launch(target: &Path) {
    if test_root().is_none() {
        let _ = Command::new(target.join(EXE)).current_dir(target).spawn();
    }
}

/// Räumt die Kopie weg, aus der das Entfernen lief: kurz nach dem Ende, denn vorher hält sich das Programm selbst fest.
pub fn clean_up_after_exit() {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;

    let folder = here();
    let ours =
        folder.starts_with(env::temp_dir()) && folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with("Takt-Entfernen-"));
    if ours {
        // Unverändert übergeben: `cmd` versteht die Anführungszeichen sonst falsch.
        let command = format!("/C ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", folder.display());
        let _ = Command::new("cmd").raw_arg(command).current_dir(env::temp_dir()).creation_flags(NO_WINDOW).spawn();
    }
}
