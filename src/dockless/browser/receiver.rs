use super::*;

// This is a desktop-only interface. The caller verifies the desktop process and
// session, then reserves browser_busy before calling us. Never accept an agent
// path, raw USB command, host filename or extended-write flag through this API.
fn check(action: &str, path: &str, exchange: bool, to: Option<&str>) -> Result<()> {
    ensure!(
        matches!(action, "list" | "get" | "put" | "mkdir" | "move"),
        "Unknown browser action"
    );
    ensure!(
        drive::valid(path) && (action == "list" || path != "/"),
        "Invalid SD path"
    );
    if action == "move" {
        ensure!(
            to.is_some_and(|dest| dest != "/" && dest != path && drive::valid(dest)),
            "Invalid move destination"
        );
    } else {
        ensure!(to.is_none(), "Unexpected destination");
    }
    if exchange {
        ensure!(
            match action {
                "list" => path == "/Orbit",
                "get" | "put" => path != "/Orbit" && drive::exchange_path(path),
                _ => false,
            },
            "Use a direct file in /Orbit"
        );
    }
    Ok(())
}

pub(in crate::dockless) fn serve(s: &Shared, cmd: &Value) -> Result<Vec<u8>> {
    let action = cmd["action"].as_str().context("Missing action")?;
    if action == "locate" {
        let parent = cmd["parent"].as_str().context("Missing folder")?;
        let name = cmd["candidate"].as_str().context("Missing name")?;
        ensure!(drive::valid(parent), "Invalid folder");
        open(s, cmd, false)?.locate(parent, name)?;
        return Ok(b"null".to_vec());
    }
    if action.starts_with("recovery_") {
        let mut d = open(s, cmd, false)?;
        return recovery::handle(&mut d, cmd);
    }
    if action == "probe" {
        {
            let st = s.data.lock().unwrap();
            ensure!(
                st.wifi_full || matches!(st.service_revision, 0x0107 | 0x0108),
                "Update the service before using the temporary file test"
            );
        }
        let mut d = open(s, cmd, false)?;
        d.probe()?;
        let mut st = s.data.lock().unwrap();
        desktop::attached(&st, cmd)?;
        st.checked_card = true;
        return Ok(b"null".to_vec());
    }
    let path = cmd["path"].as_str().context("Missing SD path")?;
    let exchange = cmd["exchange"].as_bool().context("Missing browser mode")?;
    let to = cmd
        .get("to")
        .map(|v| v.as_str().context("Invalid move destination"))
        .transpose()?;
    check(action, path, exchange, to)?;
    let mut d = open(s, cmd, exchange)?;
    execute(s, cmd, &mut d)
}

pub(super) fn open(s: &Shared, cmd: &Value, exchange: bool) -> Result<Drive> {
    let (id, wireless, full, token) = {
        let state = s.data.lock().unwrap();
        desktop::attached(&state, cmd)?;
        ensure!(state.browser_busy, "Desktop browser unavailable");
        (
            state.combo,
            state.wifi_files,
            state.wifi_full,
            state.desktop_token.clone(),
        )
    };
    let mut d = match (id, wireless) {
        (Some(usb), None) => Drive::open_for(Some(usb), exchange)?,
        (None, Some((ip, key))) if exchange || full => Drive::wireless(ip, key, full)?,
        _ => bail!("Connect USB-C for full card access"),
    };
    if full {
        d.pace(s);
    }
    let session = s.clone();
    d.authorize(false, move || {
        let state = session.data.lock().unwrap();
        state.connected
            && state.desktop_token == token
            && state.combo == id
            && state.wifi_full == full
            && !state.source_changed
            && state.browser_busy
            && !session.done.load(Ordering::Acquire)
    });
    Ok(d)
}

pub(super) fn execute(s: &Shared, cmd: &Value, d: &mut Drive) -> Result<Vec<u8>> {
    let action = cmd["action"].as_str().context("Missing action")?;
    let path = cmd["path"].as_str().context("Missing SD path")?;
    let exchange = cmd["exchange"].as_bool().context("Missing browser mode")?;
    let to = cmd.get("to").and_then(Value::as_str);
    check(action, path, exchange, to)?;
    match action {
        "list" => {
            let mut rows = d.list(path)?;
            filter_exchange(&mut rows, exchange);
            // Leave space for any IPC framing. Never silently truncate a folder.
            let listing = serde_json::to_vec(&rows)?;
            ensure!(
                listing.len() <= 15 * 1024 * 1024,
                "Folder too large for the desktop browser"
            );
            return Ok(listing);
        }
        "get" | "put" => {
            let progress = s.clone();
            d.progress = Some(Box::new(move |done, total| {
                progress.data.lock().unwrap().manager.copy_bytes = Some((done, total));
            }));
            return stream::serve(d, cmd, path, action == "put");
        }
        "mkdir" => d.mkdir(path)?,
        "move" => d.rename(path, to.context("Missing destination")?)?,
        _ => bail!("Unknown browser action"),
    }
    Ok(b"{}".to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_paths() {
        assert!(check("list", "/Orbit", true, None).is_ok());
        assert!(check("get", "/Orbit/hello", true, None).is_ok());
        assert!(check("put", "/Orbit/hello", true, None).is_ok());
        assert!(check("move", "/x", false, Some("/dir/number 2")).is_ok());
        for action in ["put", "get"] {
            for path in [
                "/",
                "/Orbit",
                "/foo",
                "/Orbit//foo",
                "/Orbit/../x",
                "/Orbit/sub/x",
                "/Orbit/OrbitDrive.session",
                "/Orbit/.private",
            ] {
                assert!(check(action, path, true, None).is_err());
            }
        }
        assert!(check("mkdir", "/Orbit/test", true, None).is_err());
        assert!(check("list", "/", true, None).is_err());
        assert!(check("move", "/Orbit/a", true, Some("/Orbit/b")).is_err());
        assert!(check("move", "/dir/a", false, Some("/dir/../b")).is_err());
        assert!(check("move", "/dir/a", false, Some("/")).is_err());
        assert!(check("remove", "/file", false, None).is_err());
        assert!(check("get", "/dir/a", false, Some("/host")).is_err());
    }
}
