use std::{
    ffi::{CString, c_char, c_void},
    path::Path,
};
unsafe extern "C" {
    fn orbit_sidebar_add(path: *const c_char) -> *mut c_void;
    fn orbit_sidebar_remove(item: *mut c_void);
    fn orbit_volume_present(path: *const c_char) -> bool;
}
pub(super) struct Item(*mut c_void);
// SAFETY: We own a single retained CF handle. SharedFileList works off the
// main thread and the handle is never dereferenced or shared by Rust.
unsafe impl Send for Item {}
impl Item {
    pub(super) fn add(path: &Path) -> Option<Self> {
        let path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        let item = unsafe { orbit_sidebar_add(path.as_ptr()) };
        (!item.is_null()).then(|| Self(item))
    }
}
impl Drop for Item {
    fn drop(&mut self) {
        unsafe { orbit_sidebar_remove(self.0) }
    }
}
pub(crate) fn present(path: &Path) -> bool {
    CString::new(path.as_os_str().as_encoded_bytes())
        .is_ok_and(|s| unsafe { orbit_volume_present(s.as_ptr()) })
}
