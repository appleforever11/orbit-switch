//! In-place update of this NRO only, with a previous-version recovery copy.
use crate::{
    https::{self, File},
    update::{self, Error, Release, Result, Slot},
};
use core::ffi::{CStr, c_char};
const CURRENT: &CStr = c"sdmc:/switch/OrbitLink/OrbitLink.nro";
const STAGE: &CStr = c"sdmc:/switch/OrbitLink/OrbitLink.download";
const BACKUP: &[u8] = concat!(
    "sdmc:/switch/OrbitLink/OrbitLink-",
    env!("CARGO_PKG_VERSION"),
    ".bak\0"
)
.as_bytes();
unsafe extern "C" {
    fn open(path: *const c_char, flags: i32, ...) -> i32;
    fn close(fd: i32) -> i32;
    fn read(fd: i32, bytes: *mut u8, len: usize) -> isize;
    fn write(fd: i32, bytes: *const u8, len: usize) -> isize;
    fn fsync(fd: i32) -> i32;
    fn unlink(path: *const c_char) -> i32;
    fn rename(src: *const c_char, dst: *const c_char) -> i32;
    fn access(path: *const c_char, mode: i32) -> i32;
}
fn path(slot: Slot) -> *const c_char {
    match slot {
        Slot::Staged => STAGE.as_ptr(),
        Slot::Current => CURRENT.as_ptr(),
        Slot::Backup => BACKUP.as_ptr().cast(),
    }
}
pub fn expected_path(name: &CStr) -> bool {
    name == CURRENT || name == c"sdmc://switch/OrbitLink/OrbitLink.nro"
}
pub fn check() -> Result<Option<Release>> {
    let mut data = [0u8; update::TOTAL];
    let mut end = 0;
    https::fetch(File::Manifest, update::TOTAL, |chunk| {
        data[end..end + chunk.len()].copy_from_slice(chunk);
        end += chunk.len();
        Ok(())
    })?;
    let release = update::verify(crate::MODEL, &data)?;
    Ok(release.newer().then_some(release))
}

fn stage(fd: i32, release: Release) -> Result<()> {
    let downloaded = https::fetch(File::Image, release.size, |bytes| {
        // SAFETY: the file descriptor was exclusively created by this operation.
        if unsafe { write(fd, bytes.as_ptr(), bytes.len()) } == bytes.len() as isize {
            Ok(())
        } else {
            Err(Error::Storage)
        }
    });
    // SAFETY: always close before reopening the file for the verification pass.
    unsafe {
        let flushed = fsync(fd) == 0;
        let closed = close(fd) == 0;
        downloaded?;
        if !flushed || !closed {
            return Err(Error::Storage);
        }
        let fd = open(STAGE.as_ptr(), 0);
        if fd < 0 {
            return Err(Error::Storage);
        }
        let result = release.validate(|buf| {
            usize::try_from(read(fd, buf.as_mut_ptr(), buf.len())).map_err(|_| Error::Storage)
        });
        if close(fd) != 0 {
            return Err(Error::Storage);
        }
        result
    }
}
pub fn install(release: Release, correct_path: bool) -> Result<()> {
    if !correct_path || !release.newer() {
        return Err(Error::Storage);
    }
    // SAFETY: constant NUL-terminated names on one volume. Stage is exclusively
    // created, and only that file may be unlinked on failure. Never remove a backup.
    unsafe {
        if access(CURRENT.as_ptr(), 0) != 0 || access(path(Slot::Backup), 0) == 0 {
            return Err(Error::Storage);
        }
        let fd = open(STAGE.as_ptr(), 0xa01, 0o600);
        if fd < 0 {
            return Err(Error::Storage);
        }
        let result = stage(fd, release).and_then(|()| {
            update::swap(|from, to| access(path(to), 0) != 0 && rename(path(from), path(to)) == 0)
        });
        if result.is_err() && result != Err(Error::Restore) {
            unlink(STAGE.as_ptr());
        }
        result
    }
}
