//! Minimal runtime library loading, so optional system libraries (libopus, libasound) are
//! looked up when needed instead of being required at build time.

use std::ffi::c_void;

/// A loaded shared library. Never unloaded: the function pointers taken from it are stored in
/// process-wide tables.
#[derive(Debug)]
pub(crate) struct Library(*mut c_void);

// SAFETY: a library handle is a process-wide token; symbol lookup is thread-safe.
unsafe impl Send for Library {}
// SAFETY: as above.
unsafe impl Sync for Library {}

impl Library {
    /// Opens the first library in `names` that loads.
    pub(crate) fn open(names: &[&str]) -> Option<Library> {
        names.iter().find_map(|n| open_one(n)).map(Library)
    }

    /// Looks up a symbol. `name` must be NUL-terminated.
    pub(crate) fn symbol(&self, name: &str) -> Option<*mut c_void> {
        debug_assert!(name.ends_with('\0'));
        let p = sym(self.0, name);
        (!p.is_null()).then_some(p)
    }
}

#[cfg(unix)]
fn open_one(name: &str) -> Option<*mut c_void> {
    let c = std::ffi::CString::new(name).ok()?;
    // SAFETY: `c` is a valid C string; RTLD_NOW resolves everything up front.
    let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    (!h.is_null()).then_some(h)
}

#[cfg(unix)]
fn sym(h: *mut c_void, name: &str) -> *mut c_void {
    // SAFETY: `h` came from dlopen and `name` is NUL-terminated.
    unsafe { libc::dlsym(h, name.as_ptr().cast()) }
}

#[cfg(windows)]
fn open_one(name: &str) -> Option<*mut c_void> {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // Only the application's own directory and System32 are searched, never the current
    // directory or PATH, so an unrelated DLL cannot be planted into the game.
    // SAFETY: `w` is NUL-terminated.
    let h = unsafe {
        LoadLibraryExW(
            w.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    (!h.is_null()).then_some(h)
}

#[cfg(windows)]
fn sym(h: *mut c_void, name: &str) -> *mut c_void {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    // SAFETY: `h` is a module handle and `name` is NUL-terminated.
    match unsafe { GetProcAddress(h, name.as_ptr()) } {
        Some(f) => f as *mut c_void,
        None => std::ptr::null_mut(),
    }
}

#[cfg(not(any(unix, windows)))]
fn open_one(_name: &str) -> Option<*mut c_void> {
    None
}

#[cfg(not(any(unix, windows)))]
fn sym(_h: *mut c_void, _name: &str) -> *mut c_void {
    std::ptr::null_mut()
}

/// Declares a table of C functions loaded at runtime.
macro_rules! dyn_api {
    ($vis:vis struct $name:ident from [$($lib:expr),+] { $(fn $f:ident($($a:ident: $t:ty),* $(,)?) -> $r:ty;)* }) => {
        #[allow(non_snake_case, dead_code)]
        $vis struct $name {
            $(pub $f: unsafe extern "C" fn($($t),*) -> $r,)*
        }

        impl $name {
            $vis fn get() -> Option<&'static $name> {
                static API: std::sync::OnceLock<Option<$name>> = std::sync::OnceLock::new();
                API.get_or_init(|| {
                    let lib = crate::audio::dl::Library::open(&[$($lib),+])?;
                    let api = $name {
                        // SAFETY: the symbol has the declared C signature.
                        $($f: unsafe { std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn($($t),*) -> $r>(lib.symbol(concat!(stringify!($f), "\0"))?) },)*
                    };
                    Some(api)
                }).as_ref()
            }
        }
    };
}

pub(crate) use dyn_api;
