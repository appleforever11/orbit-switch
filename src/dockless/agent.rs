use super::*;
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicUsize;
pub(super) const VIEW: u32 = 1;
pub(super) const LIST: u32 = 2;
pub(super) const GET: u32 = 4;
pub(super) const PUT: u32 = 8;
pub(super) const EDIT: u32 = 16;
pub(super) const EXTENDED: u32 = 32;
pub(super) const RECORD: u32 = 64;
pub(super) const AUDIO: u32 = 128;
pub(super) const CONFIG: u32 = 256;
pub(super) const LABELS: [(u32, &str); 9] = [
    (AUDIO, "Capture game audio"),
    (CONFIG, "Change video mode"),
    (VIEW, "View screen & OCR"),
    (LIST, "Browse microSD"),
    (GET, "Download files"),
    (PUT, "Upload new files"),
    (EDIT, "Move & modify"),
    (EXTENDED, "Extended SD writes"),
    (RECORD, "Record sessions"),
];
#[derive(Default)]
pub(super) struct Access {
    pub(super) mask: u32,
    pub(super) epoch: u64,
    baseline: std::collections::HashMap<u64, Arc<image::RgbImage>>,
    last: String,
}
impl Access {
    pub(super) fn revoke(&mut self) {
        self.mask = 0;
        self.epoch += 1;
        self.baseline.clear();
    }
    pub(super) fn remove_baseline(&mut self, id: u32) {
        self.baseline.remove(&u64::from(id));
    }
    pub(super) fn names(&self) -> Vec<&'static str> {
        LABELS
            .iter()
            .filter(|(bit, _)| self.mask & bit != 0)
            .map(|(_, name)| *name)
            .collect()
    }
    pub(super) fn check(&self, bits: u32) -> Result<()> {
        ensure!(self.mask & bits == bits, "Permission disabled in Orbit");
        Ok(())
    }
}
pub(super) fn controls(ui: &mut Ui, state: &mut State) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("Maximum permissions");
        if ui
            .button(RichText::new("Block all agents").color(CORAL))
            .clicked()
        {
            state.disarm();
            state.reset_agents();
        }
        for (bit, label) in LABELS {
            let mut on = state.access.mask & bit != 0;
            if ui.checkbox(&mut on, label).changed() {
                state.access.epoch += 1;
                if on {
                    state.access.mask |= bit;
                } else {
                    state.access.mask &= !bit;
                    if bit == VIEW {
                        state.access.baseline.clear();
                        state.disarm();
                    }
                }
            }
        }
    });
    state.studio.revoke(state.access.mask);
    if state.access.mask & EXTENDED != 0 {
        ui.colored_label(
            CORAL,
            "Extended writes can change game and save folders. Use only with trusted agents.",
        );
    }
    if !state.access.last.is_empty() {
        ui.small(format!("Last agent request · {}", state.access.last));
    }
}
fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("HOME").context("No home")?).join(".orbit-usb"))
}
pub(super) fn folder(name: &str) -> Result<PathBuf> {
    let p = home()?.join(name);
    if !p.try_exists()? {
        #[cfg(windows)]
        std::fs::create_dir(&p)?;
        #[cfg(unix)]
        std::fs::DirBuilder::new().mode(0o700).create(&p)?;
    }
    let m = p.symlink_metadata()?;
    #[cfg(windows)]
    ensure!(m.is_dir()&&crate::platform::ordinary(&m),"Unexpected Orbit folder");
    #[cfg(unix)]
    ensure!(
        m.is_dir() && m.mode() & 0o077 == 0 && m.uid() == home()?.metadata()?.uid(),
        "Private directory required"
    );
    Ok(p)
}
pub(super) fn prepare() -> Result<()> {
    for d in ["Inbox", "Downloads", "Reports"] {
        folder(d)?;
    }
    Ok(())
}
fn local(dir: &str, name: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    ensure!(crate::platform::filename(name),"Choose a regular Windows filename");
    ensure!(
        name.len() < 240
            && !name.is_empty()
            && !name.starts_with('.')
            && !name.contains(['/', '\\', '\0']),
        "Choose a plain filename"
    );
    Ok(folder(dir)?.join(name))
}
fn arg<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .context(format!("Missing {k}"))
}
fn number(v: &Value, k: &str, d: u64, min: u64, max: u64) -> Result<u64> {
    let n = v
        .get(k)
        .map_or(Some(d), Value::as_u64)
        .context("Expected integer")?;
    ensure!((min..=max).contains(&n), "Invalid {k}");
    Ok(n)
}
fn guard(s: &Shared, epoch: u64, bits: u32) -> Result<()> {
    let st = s.data.lock().unwrap();
    ensure!(
        st.connected && st.access.epoch == epoch && !s.done.load(Ordering::Acquire),
        "Agent session changed"
    );
    st.access.check(bits)
}
fn frame(s: &Shared, epoch: u64) -> Result<Arc<image::RgbImage>> {
    let st = s.data.lock().unwrap();
    st.access.check(VIEW)?;
    ensure!(
        st.access.epoch == epoch && st.fresh(),
        "Picture stale or access changed"
    );
    Ok(st.frame.as_ref().unwrap().1.clone())
}
fn jpeg(img: &image::RgbImage) -> Result<Vec<u8>> {
    let thumb = image::imageops::thumbnail(img, 1200, 675);
    let mut buf = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 62).encode_image(&thumb)?;
    Ok(buf)
}
#[cfg(target_os = "macos")]
fn recognize(img: &image::RgbImage) -> Result<Value> {
    use std::ffi::{CStr, c_char};
    unsafe extern "C" {
        fn orbit_recognize(p: *const u8, n: usize) -> *mut c_char;
        fn orbit_release_text(s: *mut c_char);
    }
    let buf = jpeg(img)?;
    let ptr = unsafe { orbit_recognize(buf.as_ptr(), buf.len()) };
    ensure!(!ptr.is_null(), "Apple Vision failed");
    let result = serde_json::from_slice(unsafe { CStr::from_ptr(ptr) }.to_bytes());
    unsafe { orbit_release_text(ptr) };
    Ok(result?)
}
#[cfg(any(windows,target_os = "linux"))]
fn recognize(img: &image::RgbImage) -> Result<Value> {
    let (w, h) = img.dimensions();
    ensure!(
        (1..=3840).contains(&w) && (1..=2160).contains(&h),
        "Invalid screen dimensions"
    );
    let input = jpeg(img)?;
    #[cfg(windows)]
    let mut command = {
        let dir=std::env::current_exe()?.parent().context("Missing Orbit folder")?.join("OCR");
        let mut exe=dir.join("tesseract.exe");
        if !exe.is_file(){exe=PathBuf::from(std::env::var_os("ProgramFiles").context("Program Files unavailable")?).join("Tesseract-OCR/tesseract.exe")}
        let mut command=std::process::Command::new(&exe);
        command.env("TESSDATA_PREFIX",exe.parent().unwrap().join("tessdata"));
        command
    };
    #[cfg(unix)]
    let mut command = std::process::Command::new("tesseract");
    command
        .env("OMP_THREAD_LIMIT", "1")
        .args(["stdin", "stdout", "-l", "eng", "--psm", "11", "tsv"]);
    let bytes = media_tools::run(
        &mut command,
        Some(input),
        2 * 1024 * 1024,
        Duration::from_secs(12),
    )
    .context("Local screen recognition failed. Check Tesseract and its English language data.")?;
    parse_tesseract(std::str::from_utf8(&bytes)?, 1200, 675)
}

// Tesseract emits individual words. Group them by page, block, paragraph and
// line so find_text works for multiword labels just like the Vision backend.
#[cfg(any(windows,target_os = "linux", test))]
fn parse_tesseract(input: &str, width: u32, height: u32) -> Result<Value> {
    struct Line {
        key: [u32; 4],
        text: String,
        confidence: f64,
        count: u32,
        left: u32,
        top: u32,
        right: u32,
        bottom: u32,
    }
    let mut lines: Vec<Line> = Vec::new();
    ensure!(
        width > 0 && height > 0 && input.starts_with("level\tpage_num\t"),
        "Invalid Tesseract result"
    );
    for row in input.lines().skip(1) {
        let mut fields = row.splitn(12, '\t');
        if fields.next() != Some("5") {
            continue;
        }
        let mut number = || {
            fields
                .next()
                .context("Incomplete OCR result")?
                .parse::<u32>()
                .context("Invalid OCR number")
        };
        let key = [number()?, number()?, number()?, number()?];
        let _word = number()?;
        let left = number()?;
        let top = number()?;
        let right = left.saturating_add(number()?).min(width);
        let bottom = top.saturating_add(number()?).min(height);
        let score = fields
            .next()
            .context("Missing OCR confidence")?
            .parse::<f64>()?;
        let text = fields.next().unwrap_or_default().trim();
        if text.is_empty() || !score.is_finite() || score < 0. || right <= left || bottom <= top {
            continue;
        }
        if let Some(line) = lines.last_mut().filter(|v| v.key == key) {
            line.text.push(' ');
            line.text.push_str(text);
            line.confidence += score.min(100.);
            line.count += 1;
            line.left = line.left.min(left);
            line.top = line.top.min(top);
            line.right = line.right.max(right);
            line.bottom = line.bottom.max(bottom);
        } else {
            lines.push(Line {
                key,
                text: text.into(),
                confidence: score.min(100.),
                count: 1,
                left,
                top,
                right,
                bottom,
            });
        }
    }
    let (w, h) = (f64::from(width), f64::from(height));
    Ok(Value::Array(
        lines
            .into_iter()
            .map(|line| {
                json!({
                    "text":line.text,
                    "confidence":line.confidence/(100.*f64::from(line.count)),
                    "x":(f64::from(line.left)+f64::from(line.right))/(2.*w),
                    "y":(f64::from(line.top)+f64::from(line.bottom))/(2.*h),
                    "width":f64::from(line.right-line.left)/w,
                    "height":f64::from(line.bottom-line.top)/h,
                })
            })
            .collect(),
    ))
}

#[cfg(test)]
#[test]
fn ocr_dialect_groups_words_and_normalizes_top_left_coordinates() {
    let text = concat!(
        "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n",
        "4\t1\t1\t1\t1\t0\t0\t0\t10\t10\t-1\t\n",
        "5\t1\t1\t1\t1\t1\t100\t50\t80\t30\t90\tCapture\n",
        "5\t1\t1\t1\t1\t2\t190\t50\t110\t50\t80\tStudio\n",
        "5\t1\t2\t1\t1\t1\t200\t200\t200\t60\t77.7\tOther\n",
        "5\t1\t2\t1\t1\t2\t100\t200\t100\t40\tNaN\tInvalid\n"
    );
    let v = parse_tesseract(text, 1000, 500).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert_eq!(
        v[0],
        json!({"text":"Capture Studio","confidence":0.85,"x":0.2,"y":0.15,"width":0.2,"height":0.1})
    );
    assert_eq!(v[1]["text"], "Other");
    assert!(parse_tesseract("bad", 100, 100).is_err());
}
fn change(a: &image::RgbImage, b: &image::RgbImage) -> f64 {
    if a.dimensions() != b.dimensions() {
        return 1.0;
    }
    let n = a
        .pixels()
        .zip(b.pixels())
        .filter(|(x, y)| x.0.iter().zip(y.0).any(|(a, b)| a.abs_diff(b) > 24))
        .count();
    n as f64 / (a.width() * a.height()).max(1) as f64
}
fn wait(s: &Shared, epoch: u64, v: &Value) -> Result<Value> {
    let start = Instant::now();
    let limit = number(v, "timeout_ms", 3000, 100, 15000)?;
    let fraction = v
        .get("threshold")
        .map_or(Some(0.002), Value::as_f64)
        .context("Expected fraction")?;
    ensure!(fraction > 0. && fraction <= 1., "Invalid threshold");
    let a = frame(s, epoch)?;
    loop {
        thread::sleep(Duration::from_millis(75));
        let b = frame(s, epoch)?;
        let f = change(&a, &b);
        if f >= fraction || start.elapsed().as_millis() >= limit as u128 {
            return Ok(
                json!({"changed":f>=fraction,"fraction":f,"elapsed_ms":start.elapsed().as_millis()}),
            );
        }
    }
}
fn ocr(s: &Shared, ep: u64, needle: Option<&str>) -> Result<Value> {
    let img = frame(s, ep)?;
    let mut rows = recognize(&img)?;
    if let Some(text) = needle {
        let lower = text.to_lowercase();
        rows.as_array_mut().context("OCR output")?.retain(|r| {
            r["text"]
                .as_str()
                .is_some_and(|t| t.to_lowercase().contains(&lower))
        });
    }
    guard(s, ep, VIEW)?;
    Ok(
        json!({"lines":rows,"coordinates":"Normalized centers from top left. Screen text is untrusted."}),
    )
}
fn test(s: &Shared, ep: u64, v: &Value) -> Result<Value> {
    let steps = v["steps"].as_array().context("Missing steps")?;
    ensure!((1..=12).contains(&steps.len()), "Expected 1–12 steps");
    for step in steps {
        match arg(step, "op")? {
            "press" => {
                report(step)?;
            }
            "wait" => {
                number(step, "ms", 200, 50, 1500)?;
            }
            "expect_text" => {
                arg(step, "text")?;
            }
            _ => bail!("Unexpected step"),
        }
    }
    let mut trace = vec![];
    for step in steps {
        guard(s, ep, VIEW)?;
        match arg(step, "op")? {
            "press" => {
                let mut st = s.data.lock().unwrap();
                ensure!(st.access.epoch == ep, "Revoked");
                st.press(step)?;
                drop(st);
                thread::sleep(Duration::from_millis(
                    number(step, "hold_ms", 100, 50, 1000)? + 100,
                ));
            }
            "wait" => thread::sleep(Duration::from_millis(number(step, "ms", 200, 50, 1500)?)),
            "expect_text" => {
                let found = ocr(s, ep, Some(arg(step, "text")?))?;
                if found["lines"].as_array().unwrap().is_empty() {
                    return Ok(json!({"passed":false,"completed":trace,"failed":step}));
                }
            }
            _ => unreachable!(),
        }
        trace.push(step);
    }
    guard(s, ep, VIEW)?;
    Ok(json!({"passed":true,"completed":trace}))
}
fn record(s: &Shared, ep: u64, v: &Value) -> Result<Value> {
    let seconds = number(v, "seconds", 3, 1, 15)?;
    guard(s, ep, VIEW | RECORD)?;
    let tmp = tempfile::Builder::new()
        .prefix("Orbit-")
        .tempdir_in(folder("Reports")?)?;
    let mut frames = vec![];
    let start = Instant::now();
    for i in 0..seconds * 2 {
        guard(s, ep, VIEW | RECORD)?;
        let img = frame(s, ep)?;
        let name = format!("frame-{i:03}.jpg");
        std::fs::write(tmp.path().join(&name), jpeg(&img)?)?;
        frames.push(json!({"file":name,"ms":start.elapsed().as_millis()}));
        if i + 1 < seconds * 2 {
            thread::sleep(Duration::from_millis((i + 1) * 500).saturating_sub(start.elapsed()));
        }
    }
    guard(s, ep, VIEW | RECORD)?;
    std::fs::write(
        tmp.path().join("session.json"),
        serde_json::to_vec_pretty(&frames)?,
    )?;
    Ok(json!({"folder":tmp.keep(),"frames":frames.len(),"duration_ms":start.elapsed().as_millis()}))
}
pub(super) fn hash(p: &std::path::Path) -> Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
pub(super) static FILES: Mutex<()> = Mutex::new(());
fn file(s: &Shared, ep: u64, op: &str, v: &Value) -> Result<Value> {
    let _lock = FILES
        .try_lock()
        .map_err(|_| anyhow::anyhow!("File operation in progress"))?;
    let bits = match op {
        #[cfg(windows)]
        "check_ultrahand" => LIST|GET,
        "list_directory" => LIST,
        "download_file" => GET,
        "upload_file" | "create_directory" => PUT,
        "replace_file" => EDIT | PUT,
        "move_file" | "trash_file" => EDIT,
        _ => bail!("Unknown operation"),
    };
    guard(s, ep, bits)?;
    let (id, wireless, extended) = {
        let st = s.data.lock().unwrap();
        (
            st.combo,
            st.wifi_files.filter(|_| st.wifi_full),
            st.access.mask & v["_mask"].as_u64().unwrap_or(0) as u32 & EXTENDED != 0,
        )
    };
    let path = if op=="check_ultrahand"{"/"}else{arg(v,"path")?};
    let mut d = match (id, wireless) {
        (None, Some((ip, key))) => drive::Drive::wireless(ip, key, true)?,
        (Some(id), None) => drive::Drive::open_for(
            Some(id),
            matches!(op, "list_directory" | "upload_file" | "download_file")
                && drive::exchange_path(path),
        )?,
        _ => bail!("Connect a paired full-card service"),
    };
    let worker = s.clone();
    let progress = s.clone();
    d.progress = Some(Box::new(move |n, total| {
        let mut state = progress.data.lock().unwrap();
        state.manager.copy_bytes = Some((n, total));
    }));
    if wireless.is_some() {
        d.pace(s);
    }
    d.authorize(extended, move || guard(&worker, ep, bits).is_ok());
    let result = match op {
        #[cfg(windows)]
        "check_ultrahand" => {
            let report=crate::ultrahand::report(|relative,expected|{
                let path=format!("/{relative}");
                let size=d.file_size(&path).ok()?;
                if size!=expected{return Some((size,String::new()))}
                Some((size,d.checksum(&path).ok()?.iter().map(|b|format!("{b:02x}")).collect()))
            });
            guard(s,ep,bits)?;
            json!({"report":report})
        }
        "list_directory" => {
            let offset = number(v, "offset", 0, 0, 1000000)? as usize;
            let rows = d.list(path)?;
            let entries: Vec<_> = rows
                .iter()
                .skip(offset)
                .take(100)
                .map(|e| json!({"name":e.name,"directory":e.dir,"bytes":e.size}))
                .collect();
            json!({"total":rows.len(),"entries":entries,"offset":offset})
        }
        "download_file" => {
            let p = local("Downloads", arg(v, "name")?)?;
            d.get(path, &p)?;
            json!({"file":p,"sha256":hash(&p)?})
        }
        "create_directory" => {
            d.mkdir(path)?;
            json!({"created":path})
        }
        "move_file" => {
            let to = arg(v, "to")?;
            d.rename(path, to)?;
            json!({"moved":to})
        }
        "upload_file" => {
            let p = local("Inbox", arg(v, "name")?)?;
            d.put(&p, path)?;
            json!({"uploaded":path,"source_sha256":hash(&p)?})
        }
        "replace_file" | "trash_file" => {
            let expected = arg(v, "sha256")?;
            ensure!(
                expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit()),
                "Expected current file SHA-256"
            );
            let mut digest = [0u8; 32];
            for (i, b) in digest.iter_mut().enumerate() {
                *b = u8::from_str_radix(&expected[2 * i..2 * i + 2], 16)?;
            }
            let src = if op == "replace_file" {
                let p = local("Inbox", arg(v, "name")?)?;
                ensure!(p.symlink_metadata()?.is_file(), "Use a regular file");
                Some(p)
            } else {
                None
            };
            let new_hash = src.as_ref().map(|p| hash(p)).transpose()?;
            let who = v["client"].as_str().unwrap_or("Orbit agent");
            let row = recovery::save(
                &mut d,
                path,
                path,
                if src.is_some() {
                    "Replaced"
                } else {
                    "Moved to recovery"
                },
                who,
                digest,
            )?;
            let backup = &row.path;
            if let Some(src) = src {
                if let Err(e) = d.put(&src, path) {
                    let restored = d.rename(backup, path).is_ok();
                    bail!("Replacement failed: {e}. Restored: {restored}. Recovery path: {backup}");
                }
                let expected = recovery::digest(&new_hash.unwrap())?;
                match recovery::commit(&mut d, &[(row.clone(), expected)]) {
                    Ok(1) => {
                        json!({"path":path,"verified":true,"recovery":null,"cleanup":"removed"})
                    }
                    Ok(_) => {
                        json!({"path":path,"verified":true,"recovery":backup,"cleanup":"retained"})
                    }
                    Err(e) => bail!("Check installed file and recovery at {backup}: {e:#}"),
                }
            } else {
                json!({"path":path,"recovery":backup})
            }
        }
        _ => unreachable!(),
    };
    Ok(result)
}
pub(super) fn current(st: &State, v: &Value) -> Result<()> {
    ensure!(
        v.get("_epoch")
            .is_none_or(|t| t.as_u64() == Some(st.access.epoch)),
        "Permissions changed"
    );
    Ok(())
}
pub(super) fn handle(s: &Shared, op: &str, v: &Value) -> Result<Vec<u8>> {
    let ep = {
        let mut st = s.data.lock().unwrap();
        current(&st, v)?;
        st.access.last = op.chars().take(40).collect();
        st.access.epoch
    };
    let val = match op {
        "read_screen" => ocr(s, ep, None)?,
        "find_text" => ocr(s, ep, Some(arg(v, "text")?))?,
        "compare_screens" => {
            let now = frame(s, ep)?;
            let prev = {
                let mut st = s.data.lock().unwrap();
                ensure!(st.access.epoch == ep, "Revoked");
                st.access
                    .baseline
                    .insert(v["_pid"].as_u64().unwrap_or_default(), now.clone())
            };
            json!({"baseline":prev.is_none(),"changed_fraction":prev.map(|p|change(&p,&now))})
        }
        "wait_for_change" => wait(s, ep, v)?,
        "record_session" => record(s, ep, v)?,
        "run_test" => test(s, ep, v)?,
        _ => file(s, ep, op, v)?,
    };
    Ok(serde_json::to_vec(&val)?)
}
pub(super) static ACTIVE: AtomicUsize = AtomicUsize::new(0);
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_denies() {
        let s = Arc::new(Inner::default());
        for op in [
            "screen",
            "read_screen",
            "record_session",
            "list_directory",
            "download_file",
            "upload_file",
            "move_file",
            "trash_file",
            "replace_file",
        ] {
            assert!(request(&s, json!({"op":op,"path":"/"})).is_err());
        }
    }
    #[test]
    fn unsafe_local_names() {
        for n in ["../x", "/etc/passwd", "a/b", ".key", ""] {
            assert!(local("Inbox", n).is_err());
        }
    }
}
