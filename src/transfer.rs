use anyhow::{Context, Result, ensure};
use mtp_rs::mtp::{ByteRange, NewObjectInfo, ObjectHandle, Storage};
use std::io::Read;
use std::path::Path;

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
        && !name.ends_with([' ', '.'])
}

pub fn homebrew(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    std::fs::File::open(path)?
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 128 * 1024 * 1024 && bytes.len() >= 0x80,
        "Expected a homebrew file up to 128 MB"
    );
    ensure!(&bytes[16..20] == b"NRO0", "This file has no NRO header");
    let size = u32::from_le_bytes(bytes[24..28].try_into()?) as usize;
    ensure!(
        (0x80..=bytes.len()).contains(&size),
        "Homebrew file is truncated"
    );
    Ok(bytes)
}

pub async fn upload_new(
    storage: &Storage,
    folder: Option<ObjectHandle>,
    name: &str,
    payload: Vec<u8>,
) -> Result<()> {
    ensure!(
        storage.info().is_writable,
        "This USB service only allows imports"
    );
    ensure!(valid_name(name), "Invalid destination name");
    let files = storage.list_objects(folder).await?;
    ensure!(
        !files
            .iter()
            .any(|x| x.filename.to_lowercase() == name.to_lowercase()),
        "A file with this name already exists. Choose a new name."
    );
    let length = payload.len();
    let src = bytes::Bytes::from(payload);
    let data = futures_lite::stream::iter([Ok(src.clone())]);
    let handle = storage
        .upload(folder, NewObjectInfo::file(name, length as u64), data)
        .await
        .context("USB send failed. Check the destination for a partial copy.")?;
    let mut readback = storage
        .download(handle, ByteRange::Full)
        .await
        .context("Sent, but could not verify the copy")?;
    let mut pos = 0;
    while let Some(chunk) = readback.next_chunk().await {
        let chunk = chunk?;
        ensure!(
            src.get(pos..pos + chunk.len()) == Some(chunk.as_ref()),
            "The USB readback differs from the source"
        );
        pos += chunk.len();
    }
    ensure!(pos == length, "Incomplete USB readback");
    Ok(())
}

pub async fn add_app(storage: &Storage, name: &str, bytes: Vec<u8>) -> Result<()> {
    ensure!(storage.info().is_writable, "This storage is read-only");
    ensure!(
        valid_name(name) && !name.starts_with('.'),
        "Choose a valid app name"
    );
    let apps = storage
        .list_objects(None)
        .await?
        .into_iter()
        .find(|x| x.is_folder() && x.filename.eq_ignore_ascii_case("switch"))
        .context("No switch folder on this storage")?
        .handle;
    let items = storage.list_objects(Some(apps)).await?;
    ensure!(
        !items.iter().any(|x| x.filename.eq_ignore_ascii_case(name)
            || x.filename.eq_ignore_ascii_case(&format!("{name}.nro"))),
        "This app already exists. No changes made."
    );
    let folder = storage
        .create_folder(Some(apps), name)
        .await
        .context("Could not create app folder")?;
    upload_new(storage, Some(folder), &format!("{name}.nro"), bytes).await
}
