use anyhow::{Context, Result, ensure};
use std::{
    fs,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree, Security::Cryptography::*, Storage::FileSystem::*,
};

pub fn home() -> Result<PathBuf> {
    let root = PathBuf::from(
        std::env::var_os("LOCALAPPDATA").context("Windows user profile unavailable")?,
    );
    ensure!(
        root.is_absolute() && root.is_dir(),
        "Choose a local Windows profile"
    );
    Ok(root)
}
pub fn ordinary(m: &fs::Metadata) -> bool {
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 && (m.is_dir() || m.is_file())
}
pub fn marker(path: &Path) -> Result<String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    ensure!(
        wide.len() == 4 && (wide[0] as u8).is_ascii_alphabetic() && wide[1] == 58 && wide[2] == 92,
        "Select the microSD drive root, for example E:\\"
    );
    let mut serial = 0;
    let mut name = [0u16; 32];
    unsafe {
        ensure!(
            matches!(GetDriveTypeW(wide.as_ptr()), 2 | 3),
            "Select a local card reader"
        );
        ensure!(
            GetVolumeInformationW(
                wide.as_ptr(),
                null_mut(),
                0,
                &mut serial,
                null_mut(),
                null_mut(),
                name.as_mut_ptr(),
                32
            ) != 0,
            "Cannot identify this card"
        );
    }
    let fs = String::from_utf16_lossy(&name[..name.iter().position(|v| *v == 0).unwrap_or(32)]);
    ensure!(
        matches!(fs.to_ascii_uppercase().as_str(), "FAT32" | "EXFAT") && serial != 0,
        "Choose an identified FAT32 or exFAT microSD card"
    );
    ensure!(
        fs2::available_space(path)? >= 12 * 1024 * 1024,
        "The microSD needs 12 MB free"
    );
    Ok(format!("windows:{serial}:{}", path.display()))
}
// DPAPI in current-user scope. The console handoff remains the original 32 bytes.
pub fn protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    ensure!(
        !data.is_empty() && data.len() <= 65536,
        "Invalid protected record"
    );
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        ensure!(
            ok != 0 && !output.pbData.is_null(),
            "Cannot access this Windows user's protected Orbit record"
        );
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = bytes.to_vec();
        bytes.fill(0);
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
pub fn socket_file(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(f) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
    else {
        return false;
    };
    use std::os::windows::io::AsRawHandle;
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileAttributeTagInfo,
            (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        ) != 0
            && info.ReparseTag == 0x80000023
    }
}

pub fn filename(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
        && !matches!(
            stem.as_str(),
            "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
        })
}
