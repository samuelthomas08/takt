//! Das Original braucht unter Windows ein `dlltool`, siehe ../windows-link. Dioxus und Takt
//! rufen davon nur `open` auf, und dafür reicht ein Aufruf von Windows.

use std::io::{Error, ErrorKind, Result};
use std::ptr::null;

use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

/// Öffnet eine Webadresse im Standardbrowser. Anderes wird abgelehnt, denn Windows würde auch Programme starten.
pub fn open(url: &str) -> Result<()> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(Error::new(ErrorKind::InvalidInput, "keine Webadresse"));
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, url) = (wide("open"), wide(url));
    let result = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), url.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
    // Laut Windows ist alles über 32 ein Erfolg.
    if result as usize > 32 { Ok(()) } else { Err(Error::last_os_error()) }
}
