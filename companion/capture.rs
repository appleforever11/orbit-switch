use crate::screen;
use core::ffi::c_char;
unsafe extern "C" {
    fn open(path: *const c_char, flags: i32, ...) -> i32;
    fn close(fd: i32) -> i32;
    fn write(fd: i32, bytes: *const u8, len: usize) -> isize;
    fn unlink(path: *const c_char) -> i32;
}
// SD is mounted by the SDK's default app initialization. Create new files
// exclusively, even if the user has renamed or copied a previous screenshot.
pub(crate) fn capture(data: &[u8], stride: usize) -> bool {
    #[cfg(feature = "preview")]
    let mut path = *b"sdmc:/switch/OrbitLinkPreview/OrbitLink-00.bmp\0";
    #[cfg(feature = "unified")]
    let mut path = *b"sdmc:/switch/Orbit-00.bmp\0";
    #[cfg(not(any(feature = "preview", feature = "unified")))]
    let mut path = *b"sdmc:/switch/OrbitLink-00.bmp\0";
    for i in 0..100 {
        let n = path.len() - 7;
        path[n] = b'0' + i / 10;
        path[n + 1] = b'0' + i % 10;
        // SAFETY: NUL-terminated path and open flags from devkitA64 newlib
        // (O_WRONLY | O_CREAT | O_EXCL). The descriptor is local to this call.
        unsafe {
            let fd = open(path.as_ptr().cast(), 0xa01, 0o600);
            if fd < 0 {
                continue;
            }
            let ok = screen::bmp(data, stride, |b| {
                write(fd, b.as_ptr(), b.len()) == b.len() as isize
            });
            if close(fd) == 0 && ok {
                return true;
            }
            unlink(path.as_ptr().cast());
            break;
        }
    }
    false
}
