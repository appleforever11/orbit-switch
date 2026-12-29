// Local DNS diagnostics. No console networking or system DNS fallback.
use super::*;
use anyhow::{Context as _, Result, ensure};
use chrono::{Local, NaiveDateTime};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom},
    net::{Ipv4Addr, UdpSocket},
    os::fd::AsRawFd,
    path::Path,
    process::Command,
};
const WINDOW: i64 = 900;
const TEST: &str = "conntest.nintendowifi.net";
const NAMES: [&str; 5] = [
    "atum.hb.snv.nintendo.net",
    "nppl.c.app.nintendowifi.net",
    "receive-lp1.er.nintendo.net",
    "www.nintendo.com",
    "nintendo.net",
];
#[derive(serde::Deserialize)]
struct Profile {
    resolver: Ipv4Addr,
    console: Ipv4Addr,
    directory: PathBuf,
    interface: String,
    service: String,
}
fn profile() -> PathBuf {
    config().with_file_name("Nintendo DNS.json")
}
fn tail(path: &Path, limit: u64) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len > limit {
        file.seek(SeekFrom::Start(len - limit))?;
    }
    let mut bytes = vec![];
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
fn timestamp(text: &str) -> Option<i64> {
    NaiveDateTime::parse_from_str(text.get(..19)?, "%Y-%m-%d %H:%M:%S")
        .ok()?
        .and_local_timezone(Local)
        .single()
        .map(|d| d.timestamp())
}
fn time(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%b %-d, %-I:%M:%S %p")
                .to_string()
        })
        .unwrap_or_default()
}
#[derive(Default, Debug)]
struct Evidence {
    heartbeat: Option<i64>,
    last: Option<i64>,
    denied: Option<i64>,
    alarm: Option<String>,
    counts: BTreeMap<String, usize>,
    recent: Vec<String>,
    history: Vec<(i64, String)>,
}
fn parse(text: &str, ip: Ipv4Addr, client: Ipv4Addr, exceptions: &[String], now: i64) -> Evidence {
    let (ip, client) = (ip.to_string(), client.to_string());
    let mut e = Evidence::default();
    for line in text.lines() {
        let Some(fields) = line.get(19..) else {
            continue;
        };
        let mut parts = fields.split_whitespace();
        if parts.next() != Some("DNS") {
            continue;
        }
        let (Some(source), Some(kind), Some(name), Some(action)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if source != ip && source != client {
            continue;
        }
        let Some(t) = timestamp(line) else { continue };
        if t > now {
            continue;
        }
        let rest = parts;
        let local = action == "TEST" && kind == "A" && rest.clone().eq(["->", &ip]);
        if source == ip {
            if name == TEST && local {
                e.heartbeat = Some(t);
            }
            continue;
        }
        e.last = Some(t);
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        if !name.contains("nintendo") {
            continue;
        }
        let denied = action == "REFUSED" && rest.clone().eq(["(deny", "list)"]);
        if denied && kind == "A" {
            e.history.push((t, name.clone()));
        }
        if now - t > WINDOW {
            continue;
        }
        if denied {
            e.denied = Some(t);
            *e.counts.entry(kind.into()).or_default() += 1;
            e.recent.push(format!("{}   {kind}   {name}", time(t)));
        } else if !(exceptions.contains(&name)
            && (local || (kind != "A" && action == "TEST" && rest.eq(["(no", "answer)"]))))
        {
            e.alarm = Some(format!("{} · {kind} {name} · {action}", time(t)));
        }
    }
    e
}
fn saved(text: &str, e: &Evidence) -> String {
    let Some((_, block)) = text.rsplit_once("=== 90DNS Testing Utility") else {
        return "No complete 90DNS report found.".into();
    };
    let Some(t) = block
        .lines()
        .find_map(|l| timestamp(l.strip_prefix("Time: ")?))
    else {
        return "Missing console timestamp.".into();
    };
    let mut rows = vec![];
    let mut missing = 0;
    let mut offline = false;
    for line in block
        .lines()
        .skip_while(|s| !s.starts_with("Domain "))
        .skip(1)
        .take_while(|s| !s.starts_with("Summary:"))
    {
        let mut fields = line.split_whitespace();
        let (Some(name), Some(result)) = (fields.next(), fields.next()) else {
            continue;
        };
        if !name.contains('.') {
            continue;
        }
        offline |= result == "offline";
        missing += usize::from(result == "unresolved");
        rows.push(name.to_ascii_lowercase());
    }
    let mut msg = format!(
        "{} (console clock) · {missing}/{} unresolved. ",
        time(t),
        rows.len()
    );
    if offline || block.contains("Network unavailable") {
        msg.push_str("Network unavailable during this run.");
        return msg;
    }
    if rows.len() != 35 || !block.contains("Summary:") {
        msg.push_str("Incomplete or unsupported report.");
        return msg;
    }
    if missing != rows.len() {
        msg.push_str("Some names were not reported as unresolved.");
        return msg;
    }
    // Match an ordered burst, including repeated names. Never count incidental
    // queries scattered across a long interval as a test run.
    let candidates: Vec<_> = e
        .history
        .windows(rows.len())
        .filter(|window| {
            (window[0].0 - t).abs() <= 180
                && window.last().unwrap().0 - window[0].0 <= 30
                && window.iter().map(|(_, name)| name).eq(rows.iter())
        })
        .collect();
    if let [window] = candidates.as_slice() {
        msg.push_str(&format!(
            "Matching sequence of 35 IPv4 refusals at {} ({:+} s). Historical evidence only.",
            time(window[0].0),
            window[0].0 - t
        ));
    } else {
        msg.push_str("No unique matching DNS burst. Blocking unverified for this run.");
    }
    msg
}

fn output(tool: &str, args: &[&str]) -> Result<String> {
    let o = Command::new(tool).args(args).output()?;
    ensure!(o.status.success(), "Could not verify {tool}");
    Ok(String::from_utf8(o.stdout)?)
}
fn loopback(ip: Ipv4Addr) -> Result<UdpSocket> {
    let socket = UdpSocket::bind((ip, 0))?;
    // SAFETY: Darwin accepts an interface index of type unsigned int. The socket
    // stays alive for the duration of both calls. Never fall back to another route.
    unsafe {
        let index = libc::if_nametoindex(c"lo0".as_ptr());
        ensure!(
            index != 0
                && libc::setsockopt(
                    socket.as_raw_fd(),
                    libc::IPPROTO_IP,
                    libc::IP_BOUND_IF,
                    std::ptr::from_ref(&index).cast(),
                    std::mem::size_of_val(&index) as _
                ) == 0,
            "Cannot confine DNS checks to loopback"
        );
    }
    socket.connect((ip, 53))?;
    socket.set_read_timeout(Some(Duration::from_millis(1500)))?;
    Ok(socket)
}
#[derive(Clone, Copy)]
enum Expect {
    Answer,
    Empty,
    Deny,
    Local(Ipv4Addr),
}
fn query(socket: &UdpSocket, name: &str, qtype: u16, expect: Expect) -> Result<()> {
    let mut q = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    getrandom::fill(&mut q[..2]).map_err(|_| anyhow::anyhow!("DNS transaction ID unavailable"))?;
    for label in name.split('.') {
        q.push(label.len() as u8);
        q.extend(label.as_bytes());
    }
    q.push(0);
    q.extend(qtype.to_be_bytes());
    q.extend([0, 1]);
    socket.send(&q)?;
    let mut buf = [0; 4096];
    let n = socket.recv(&mut buf)?;
    let r = &buf[..n];
    ensure!(
        n >= q.len()
            && r[..2] == q[..2]
            && r[2] & 0xfa == 0x80
            && r[4..6] == [0, 1]
            && r[12..q.len()] == q[12..],
        "Invalid DNS reply"
    );
    let count = u16::from_be_bytes([r[6], r[7]]);
    let code = r[3] & 15;
    let answer = &r[q.len()..];
    let ok = match expect {
        Expect::Deny => code == 3 && count == 0 && r[2] & 4 != 0,
        Expect::Empty => code == 0 && count == 0,
        Expect::Answer => code == 0 && count > 0 && answer.len() >= 16,
        Expect::Local(ip) => {
            code == 0
                && count == 1
                && answer.len() >= 16
                && answer[..6] == [192, 12, 0, 1, 0, 1]
                && answer[10..12] == [0, 4]
                && answer[12..16] == ip.octets()
        }
    };
    ensure!(ok, "Unexpected DNS result (code {code}, {count} answers)");
    Ok(())
}
#[derive(Debug)]
pub(crate) struct Report {
    at: i64,
    evidence: Evidence,
    tests: Vec<(String, Option<String>)>,
    saved: String,
}
fn check(card: Option<PathBuf>) -> Result<Report> {
    let p: Profile = serde_json::from_slice(&fs::read(profile()).context("No local DNS profile")?)?;
    ensure!(
        p.resolver.is_private() && p.console.is_private() && p.resolver != p.console,
        "Check DNS profile addresses"
    );
    let service = output(
        "/bin/launchctl",
        &["print", &format!("system/{}", p.service)],
    )?;
    ensure!(
        service.lines().any(|l| l.trim() == "state = running"),
        "DNS service is not running"
    );
    let interface = output("/sbin/ifconfig", &[&p.interface])?;
    let ip = p.resolver.to_string();
    ensure!(
        interface
            .lines()
            .any(|l| l.split_whitespace().take(2).eq(["inet", &ip])),
        "Resolver address missing on this Mac"
    );
    let route = output("/sbin/route", &["-n", "get", &ip])?;
    ensure!(
        route.lines().any(|l| l.trim() == "interface: lo0"),
        "Resolver is not on loopback"
    );
    let exceptions: Vec<_> = tail(&p.directory.join("conntest.txt"), 65536)?
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let log = tail(&p.directory.join("run/dns.log"), 5 * 1024 * 1024)?;
    let at = Local::now().timestamp();
    let evidence = parse(&log, p.resolver, p.console, &exceptions, at);
    let saved = card
        .and_then(|root| tail(&root.join("90dns-test-log.txt"), 512 * 1024).ok())
        .map(|s| saved(&s, &evidence))
        .unwrap_or_else(|| {
            "No report available. Mount the microSD in Orbit to compare the last 90DNS run.".into()
        });
    let socket = loopback(p.resolver)?;
    let mut tests = vec![];
    let mut probe = |name: &str, kind: u16, want: Expect| {
        let result = query(&socket, name, kind, want);
        tests.push((
            format!("{}   {name}", if kind == 1 { "A" } else { "AAAA" }),
            result.err().map(|e| e.to_string()),
        ));
    };
    probe("www.youtube.com", 1, Expect::Answer);
    probe("www.youtube.com", 28, Expect::Empty);
    probe("api.github.com", 1, Expect::Answer);
    probe("ctest.cdn.nintendo.net", 1, Expect::Local(p.resolver));
    probe("ctest.cdn.nintendo.net", 28, Expect::Empty);
    probe("example.com", 1, Expect::Deny);
    for name in NAMES {
        for kind in [1, 28] {
            probe(name, kind, Expect::Deny);
        }
    }
    Ok(Report {
        at,
        evidence,
        tests,
        saved,
    })
}
impl Report {
    fn verdict(&self, now: i64) -> (&'static str, Color32) {
        let e = &self.evidence;
        if e.alarm.is_some() {
            return ("Unexpected Nintendo DNS response", CORAL);
        }
        if now < self.at || now - self.at > 60 {
            return ("Check expired · Run again", MUTED);
        }
        if self.tests.iter().any(|(_, err)| err.is_some()) {
            return ("DNS check failed · Review results", CORAL);
        }
        if e.heartbeat.is_none_or(|t| self.at - t > 30) {
            return ("Resolver heartbeat missing", CORAL);
        }
        if e.denied.is_none_or(|t| now - t > WINDOW) {
            return (
                "Filter running · No recent Nintendo refusals from Switch",
                MUTED,
            );
        }
        ("Nintendo DNS requests refused for Switch", OK)
    }
}
#[derive(Default)]
pub(crate) struct State {
    pub configured: bool,
    running: bool,
    result: Option<Result<Report, String>>,
}
impl State {
    pub fn load() -> Self {
        Self {
            configured: profile().is_file(),
            ..Default::default()
        }
    }
    pub fn finish(&mut self, r: Result<Report, String>) {
        self.running = false;
        self.result = Some(r);
    }
}
impl App {
    pub(crate) fn start_dns(&mut self) {
        if self.dns.running {
            return;
        }
        self.dns.running = true;
        self.dns.result = None;
        let card=self.browser.mount.as_ref()
            .filter(|m|matches!(&m.drive.source,Source::Usb{product,..} if product.contains("Switch 2")))
            .map(|m|m.path.clone());
        let card = if self.shot.is_some() {
            std::env::var_os("ORBIT_STORAGE_FIXTURE").map(PathBuf::from)
        } else {
            card
        };
        self.background(move || Message::Dns(check(card).map_err(|e| format!("{e:#}"))));
    }
    pub(crate) fn dns_panel(&mut self, ui: &mut Ui) {
        if self.dns.running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking local DNS and recent Switch activity…");
            });
            return;
        }
        if panels::primary(ui, "Check again") {
            self.start_dns();
            return;
        }
        match &self.dns.result {
            None => {}
            Some(Err(err)) => {
                ui.colored_label(CORAL, "DNS protection unverified");
                note(ui, err);
            }
            Some(Ok(report)) => {
                ui.ctx().request_repaint_after(Duration::from_secs(5));
                let (text, color) = report.verdict(Local::now().timestamp());
                ui.add_space(6.);
                ui.label(RichText::new(text).font(bold(19.)).color(color));
                note(ui, format!("Checked {} · Last 15 minutes", time(report.at)));
                let e = &report.evidence;
                if let Some(alert) = &e.alarm {
                    ui.colored_label(CORAL, alert);
                }
                ui.separator();
                ui.strong("Switch activity");
                note(
                    ui,
                    format!(
                        "Last DNS request   {}",
                        e.last.map(time).unwrap_or_else(|| "None in log".into())
                    ),
                );
                if let Some(t) = e.denied {
                    note(ui, format!("Last Nintendo refusal   {}", time(t)));
                }
                if !e.counts.is_empty() {
                    ui.collapsing(
                        format!(
                            "{} refusals · {}",
                            e.recent.len(),
                            e.counts
                                .iter()
                                .map(|(k, n)| format!("{k} {n}"))
                                .collect::<Vec<_>>()
                                .join(" · ")
                        ),
                        |ui| {
                            for line in e.recent.iter().rev().take(12) {
                                note(ui, line);
                            }
                        },
                    );
                }
                ui.separator();
                ui.strong("Mac resolver");
                note(
                    ui,
                    format!(
                        "Service running · Local address verified · Heartbeat {}",
                        e.heartbeat.map(time).unwrap_or_else(|| "missing".into())
                    ),
                );
                let passed = report.tests.iter().filter(|(_, err)| err.is_none()).count();
                ui.collapsing(
                    format!("{passed} of {} DNS checks passed", report.tests.len()),
                    |ui| {
                        for (title, err) in &report.tests {
                            if let Some(err) = err {
                                ui.colored_label(CORAL, format!("{title} · {err}"));
                            } else {
                                ui.label(format!("Passed   {title}"));
                            }
                        }
                    },
                );
                ui.separator();
                ui.strong("Last console test · 90DNS");
                note(ui, &report.saved);
            }
        }
        ui.separator();
        note(
            ui,
            "DNS evidence only. The console is identified by its reserved address. Router rules, other networks, direct IP traffic and encrypted DNS are unverified.",
        );
    }
}

pub(crate) fn diagnostic() -> anyhow::Result<()> {
    let r = check(None)?;
    println!(
        "{} · {} probes · {:?} · {}",
        r.verdict(Local::now().timestamp()).0,
        r.tests.len(),
        r.evidence.counts,
        r.evidence.denied.map(time).unwrap_or_default()
    );
    let healthy = r.verdict(Local::now().timestamp()).1 == OK;
    for (test, err) in r.tests {
        if let Some(reason) = err {
            println!("{test} · {reason}");
        }
    }
    ensure!(healthy, "DNS evidence incomplete or failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn evidence(lines: &str) -> Evidence {
        let now = timestamp("2026-04-19 15:02:00").unwrap();
        let text = format!("2026-04-19 15:01:59 DNS 10.0.0.1 A {TEST} TEST -> 10.0.0.1\n{lines}");
        parse(
            &text,
            "10.0.0.1".parse().unwrap(),
            "10.0.0.2".parse().unwrap(),
            &[TEST.into()],
            now,
        )
    }
    #[test]
    fn distinguish_recent_refusal_from_silence_and_alarm() {
        let now = timestamp("2026-04-19 15:02:00").unwrap();
        let mut report = Report {
            at: now,
            evidence: evidence(
                "2026-04-19 15:01:30 DNS 10.0.0.3 A nintendo.net REFUSED (deny list)\n2026-04-19 14:45:00 DNS 10.0.0.2 A nintendo.net REFUSED (deny list)",
            ),
            tests: vec![("control".into(), None)],
            saved: String::new(),
        };
        assert_eq!(report.verdict(now).1, MUTED);
        report.evidence = evidence(&format!(
            "2026-04-19 15:01:42 DNS 10.0.0.2 A {TEST} TEST -> 10.0.0.1\n2026-04-19 15:01:43 DNS 10.0.0.2 AAAA nintendo.net REFUSED (deny list)"
        ));
        assert_eq!(report.verdict(now).1, OK);
        assert_eq!(report.verdict(now + 62).1, MUTED);
        report.tests[0].1 = Some("timeout".into());
        assert_eq!(report.verdict(now).1, CORAL);
        report.tests[0].1 = None;
        report.evidence.heartbeat = None;
        assert_eq!(report.verdict(now).1, CORAL);
        for line in [
            "nintendo.net ALLOW 1 answer(s)",
            "conntest.nintendowifi.net TEST -> 10.0.0.4",
            "nintendo.net TEST -> 10.0.0.1",
        ] {
            report.evidence = evidence(&format!("2026-04-19 15:01:30 DNS 10.0.0.2 A {line}"));
            assert_eq!(report.verdict(now).1, CORAL);
        }
    }
    #[test]
    fn saved_runs_require_a_complete_ordered_burst() {
        let header = "=== 90DNS Testing Utility v1 ===\nTime: 2026-04-19 15:00:00 (console clock)\nDomain Legacy Async\n";
        let mut text = header.to_string();
        let mut log = String::new();
        for i in 0..35 {
            text.push_str(&format!("{i}.nintendo.net unresolved N/A\n"));
            log.push_str(&format!(
                "2026-04-19 15:01:40 DNS 10.0.0.2 A {i}.nintendo.net REFUSED (deny list)\n"
            ));
        }
        text.push_str("Summary: Legacy 0/35 blocked\n");
        let e = evidence(&log);
        assert!(saved(&text, &e).contains("+100 s"));
        assert!(saved(&text, &evidence("")).contains("unverified"));
        assert!(saved(&text.replace("unresolved", "offline"), &e).contains("unavailable"));
        assert!(saved(&(text + header), &e).contains("Incomplete"));
    }
}
