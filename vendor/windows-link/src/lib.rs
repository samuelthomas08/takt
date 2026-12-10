//! Wie das Original von Microsoft, mit einer Ausnahme: Mit der GNU-Werkzeugkette bindet es die
//! fertige Importbibliothek aus `windows_x86_64_gnu` ein. Das Original erzeugt sie bei jedem Bau
//! selbst und braucht dafür ein `dlltool`, das Rust unter Windows nicht vollständig mitbringt.
#![no_std]

#[cfg(target_env = "msvc")]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $($function:tt)*) => (
        #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
        extern $abi {
            $(#[link_name=$link_name])?
            pub fn $($function)*;
        }
    )
}

#[cfg(not(target_env = "msvc"))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $($function:tt)*) => (
        #[link(name = "windows.0.53.0")]
        extern $abi {
            $(#[link_name=$link_name])?
            pub fn $($function)*;
        }
    )
}
