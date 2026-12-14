//! De paar Windows-functies die md-view nodig heeft, rechtstreeks uit user32, kernel32 en bcrypt.

#[cfg(windows)]
mod imp {
    use std::{ffi::OsStr, ffi::c_void, os::windows::ffi::OsStrExt, ptr::null_mut};

    type Hwnd = *mut c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, kind: u32) -> i32;
        fn AllowSetForegroundWindow(pid: u32) -> i32;
        fn EnumWindows(cb: unsafe extern "system" fn(Hwnd, isize) -> i32, lp: isize) -> i32;
        fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, len: i32) -> i32;
        fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, len: i32) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(attr: *const c_void, owner: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(alg: *mut c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
    }

    fn w(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub fn melding(tekst: &str) {
        unsafe { MessageBoxW(null_mut(), w(tekst).as_ptr(), w("md-view").as_ptr(), 0x30) };
    }

    /// Houdt de naam bezet zolang het proces loopt.
    pub struct Slot(#[allow(dead_code)] *mut c_void);

    /// Some als dit het eerste md-view-proces van deze aanmelding is.
    pub fn eerste_instantie() -> Option<Slot> {
        const ERROR_ALREADY_EXISTS: u32 = 183;
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, w(r"Local\md-view").as_ptr()) };
        if h.is_null() {
            return None;
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // Direct sluiten: anders blijft de naam bestaan als het eerste proces stopt.
            unsafe { CloseHandle(h) };
            return None;
        }
        Some(Slot(h))
    }

    pub fn willekeurig() -> [u8; 16] {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 2;
        let mut b = [0u8; 16];
        let st = unsafe {
            BCryptGenRandom(
                null_mut(),
                b.as_mut_ptr(),
                16,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        assert_eq!(st, 0, "BCryptGenRandom mislukt");
        b
    }

    /// Laat het eerste md-view-proces (of Edge) het venster naar voren halen.
    pub fn sta_voorgrond_toe() {
        unsafe { AllowSetForegroundWindow(u32::MAX) }; // ASFW_ANY
    }

    /// Haalt het Edge-venster waarvan de titel met `begin` start naar voren.
    pub fn naar_voren(begin: &str) {
        struct Zoek<'a>(&'a str, Hwnd);
        unsafe extern "system" fn elk(h: Hwnd, lp: isize) -> i32 {
            let z = unsafe { &mut *(lp as *mut Zoek) };
            let mut buf = [0u16; 512];
            if unsafe { IsWindowVisible(h) } == 0 {
                return 1;
            }
            let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 512) } as usize;
            if String::from_utf16_lossy(&buf[..n]) != "Chrome_WidgetWin_1" {
                return 1;
            }
            let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), 512) } as usize;
            if String::from_utf16_lossy(&buf[..n]).starts_with(z.0) {
                z.1 = h;
                return 0;
            }
            1
        }
        let mut z = Zoek(begin, null_mut());
        unsafe { EnumWindows(elk, &mut z as *mut Zoek as isize) };
        if !z.1.is_null() {
            unsafe {
                if IsIconic(z.1) != 0 {
                    ShowWindow(z.1, 9); // SW_RESTORE
                }
                SetForegroundWindow(z.1);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Slot;
    pub fn melding(tekst: &str) {
        eprintln!("{tekst}");
    }
    pub fn eerste_instantie() -> Option<Slot> {
        Some(Slot)
    }
    pub fn willekeurig() -> [u8; 16] {
        use std::hash::{BuildHasher, RandomState};
        let a = RandomState::new().hash_one(0u8).to_le_bytes();
        let b = RandomState::new().hash_one(1u8).to_le_bytes();
        let mut r = [0u8; 16];
        r[..8].copy_from_slice(&a);
        r[8..].copy_from_slice(&b);
        r
    }
    pub fn sta_voorgrond_toe() {}
    pub fn naar_voren(_: &str) {}
}

pub use imp::*;

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
