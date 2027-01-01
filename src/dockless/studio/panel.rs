// Shared Capture Studio. Widgets consume a receiver snapshot and emit at most
// one explicit action. A stale snapshot never authorizes a capture change.
use super::*;

fn flag(v: &Value, key: &str, fallback: bool) -> Result<bool> {
    v.get(key)
        .map_or(Some(fallback), Value::as_bool)
        .context("Expected a switch value")
}

fn number(v: &Value, key: &str, fallback: u64) -> Result<u64> {
    v.get(key)
        .map_or(Some(fallback), Value::as_u64)
        .context("Expected a nonnegative integer")
}

fn configure(studio: &mut Studio, cmd: &Value) -> Result<()> {
    ensure!(
        ["game_audio", "high_bitrate", "level", "replay_seconds"]
            .iter()
            .any(|k| cmd.get(*k).is_some()),
        "Missing capture setting"
    );
    // Validate the entire patch before clearing any buffered video.
    let muted = !flag(cmd, "game_audio", !studio.muted)?;
    let high = flag(cmd, "high_bitrate", studio.high)?;
    let level = number(cmd, "level", studio.level.unwrap_or(100).into())?;
    let seconds = number(cmd, "replay_seconds", studio.replay.seconds.into())?;
    ensure!(level <= 100, "Choose a recording level from 0 to 100");
    ensure!(
        matches!(seconds, 0 | 30 | 60 | 120),
        "Choose Off, 30, 60 or 120 seconds"
    );
    let reset = muted != studio.muted || seconds != u64::from(studio.replay.seconds);
    ensure!(
        studio.finish.is_none() || (!reset && high == studio.high),
        "Finish recording before changing capture settings"
    );
    if reset {
        studio.replay.reset();
    }
    studio.muted = muted;
    studio.high = high;
    studio.level = Some(level as u8);
    studio.replay.seconds = seconds as u32;
    Ok(())
}

pub(super) fn perform(st: &mut State, cmd: &Value) -> Result<()> {
    let action = cmd["action"].as_str().context("Missing capture action")?;
    if action == "capture_status" {
        return Ok(());
    }
    ensure!(
        !st.studio.agent_capture(),
        "An agent owns this recording or an export is finishing"
    );
    // A user may always finish their own movie, even during a USB transfer.
    match action {
        "pause_recording" | "resume_recording" | "stop_recording" => {
            let m = st.studio.movie.as_mut().context("No local recording")?;
            if action == "stop_recording" {
                st.studio.stop();
            } else {
                m.pause(action == "pause_recording")?;
            }
            return Ok(());
        }
        _ => {}
    }
    // A local Wi-Fi listener may mute playback without dropping the controller.
    // Do not open the general media configuration path during a lease.
    if st.wifi_input.is_some()
        && action == "configure"
        && cmd["game_audio"].is_boolean()
        && !st.studio.active()
        && !st.browser_busy
        && ["replay_seconds", "level", "high_bitrate"]
            .iter()
            .all(|&k| cmd.get(k).is_none())
    {
        return configure(&mut st.studio, cmd);
    }
    ensure!(
        (!st.manager.locked() || (st.manager.local_active() && matches!(action,"start_recording"|"save_replay"))) && !st.browser_busy,
        "Wait for the active operation to finish"
    );
    match action {
        "configure" => configure(&mut st.studio, cmd),
        "start_recording" => {
            let audio = flag(cmd, "audio", !st.studio.muted)?;
            let seconds = number(cmd, "max_seconds", 14_400)?;
            ensure!((1..=14_400).contains(&seconds), "Choose 1 to 14400 seconds");
            st.begin(false, audio, seconds)
        }
        "capture_profile" => {
            ensure!(
                st.fresh() && st.studio.pending.is_none(),
                "Wait for fresh video"
            );
            let (height, balanced) = parse_profile(cmd)?;
            st.profile(height, balanced)
        }
        "save_replay" => {
            ensure!(
                st.studio.finish.is_none(),
                "Finish recording before saving a replay"
            );
            ensure!(
                st.fresh() && st.studio.pending.is_none(),
                "Wait for fresh video"
            );
            let high = st.studio.high;
            st.studio.finish = Some(st.studio.replay.save(high)?);
            st.studio.last = Value::Null;
            Ok(())
        }
        _ => bail!("Unknown desktop capture operation"),
    }
}

pub(in crate::dockless) fn open_captures() -> Result<()> {
    let dir = agent::folder("Captures")?;
    #[cfg(target_os = "macos")]
    let opener = "/usr/bin/open";
    #[cfg(not(target_os = "macos"))]
    let opener = if cfg!(windows){"explorer.exe"}else{"xdg-open"};
    let mut child = std::process::Command::new(opener).arg(dir).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(in crate::dockless) fn draw(
    ui: &mut Ui,
    status: &Value,
    expanded: &mut bool,
    pending: bool,
    screenshot: Option<&str>,
) -> Option<Value> {
    let mut cmd = None;
    let size = &status["size"];
    let fresh = status["fresh"] == true;
    let movie = status["recording"] == true;
    let agent = status["owner"] == "agent";
    let finishing = status["finishing"] == true;
    let ready = !pending && status["busy"] != true && !finishing && !agent;
    let editable = ready && !movie;
    let stable = fresh && status["profile_pending"] != true;
    let audio = &status["game_audio"];
    let mut sound = status["game_audio_enabled"] == true;
    let replay = status["replay_seconds"].as_u64().unwrap_or(0);
    ui.group(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Capture Studio");
            if fresh && size.is_array() {
                ui.small(format!("{} × {}   ·   {:.0} fps   ·   {:.1} Mb/s", size[0],size[1],status["fps"].as_f64().unwrap_or(0.),status["usb_mbps"].as_f64().unwrap_or(0.)));
            } else {
                ui.small("Waiting for live video…");
            }
            if movie {
                let sec = status["elapsed_ms"].as_u64().unwrap_or(0)/1000;
                let owner = if agent { "Agent" } else { "Local" };
                let state = if status["paused"] == true { "paused" } else { "recording" };
                ui.colored_label(CORAL,format!("● {owner} {state}   {:02}:{:02}   ·   {} dropped",sec/60,sec%60,status["dropped"]));
            }
            if ui.add_enabled(!pending,egui::Button::new("Show captures")).clicked() {
                cmd = Some(json!({"action":"show_captures"}));
            }
            if pending { ui.spinner(); }
        });
        ui.horizontal_wrapped(|ui| {
            if movie {
                if !agent {
                    let paused = status["paused"] == true;
                    if ui.add_enabled(!pending,egui::Button::new(if paused { "Resume" } else { "Pause" })).clicked() {
                        cmd = Some(json!({"action":if paused { "resume_recording" } else { "pause_recording" }}));
                    }
                    if ui.add_enabled(!pending,egui::Button::new("Stop recording")).clicked() {
                        cmd = Some(json!({"action":"stop_recording"}));
                    }
                }
                ui.small(if status["audio"] == true { "Game audio on" } else { "Video only" });
            } else if finishing {
                ui.spinner();
                ui.label("Saving MP4…");
            } else {
                if ui.add_enabled(editable && stable && (!sound || audio["receiving"] == true),egui::Button::new(RichText::new("● Record").color(CORAL)))
                    .on_disabled_hover_text("Wait for live video and audio, or turn off Game audio.").clicked() {
                    // The receiver has the latest game audio setting even between polls.
                    cmd = Some(json!({"action":"start_recording"}));
                }
                if ui.add_enabled(editable,egui::Checkbox::new(&mut sound,"Game audio")).changed() {
                    cmd = Some(json!({"action":"configure","game_audio":sound}));
                }
            }
            if audio["receiving"] == true {
                let peak = audio["peak"].as_u64().unwrap_or(0);
                ui.add(egui::ProgressBar::new(peak as f32 / 32768.).desired_width(52.).desired_height(7.)).on_hover_text("Console input · 48 kHz stereo");
                if peak == 0 { ui.small("Silent"); }
            } else {
                ui.small("No audio signal");
            }
            if ui.add_enabled(fresh && !pending,egui::Button::new("Screenshot")).clicked() {
                cmd = Some(json!({"action":"save_screenshot"}));
            }
            if ui.add_enabled(fresh,egui::Button::new("Full screen")).clicked() {
                *expanded = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(editable && stable,|ui|{
                for (label,h,cap) in [("720p60",720,60),("720p30",720,30),("1080p",1080,60)] {
                    let selected = size[1] == h && status["frame_cap"] == cap;
                    if ui.selectable_label(selected,label).clicked() && !selected {
                        cmd = Some(json!({"action":"capture_profile","profile":label}));
                    }
                }
            });
            let mut high = status["high_bitrate"] == true;
            if ui.add_enabled(editable,egui::Checkbox::new(&mut high,"High bitrate")).on_hover_text("24 Mb/s target instead of 12 Mb/s").changed() {
                cmd = Some(json!({"action":"configure","high_bitrate":high}));
            }
            if replay != 0 && ui.add_enabled(editable && stable && status["replay_ready"] == true,egui::Button::new("Save replay")).on_disabled_hover_text("Finish recording and wait for buffered video.").clicked() {
                cmd = Some(json!({"action":"save_replay"}));
            }
            if let Some(file) = screenshot {
                ui.small("Screenshot saved").on_hover_text(file);
            } else if let Some(file) = status["last"]["file"].as_str() {
                ui.small("Saved").on_hover_text(file);
            }
            if let Some(error) = status["last"]["error"].as_str() { ui.colored_label(CORAL,error); }
        });
        ui.collapsing("Audio level and instant replay",|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Recording level");
                // Keep a drag local and publish once on release, not once per display frame.
                let id = ui.id().with("capture-level");
                let mut level = ui.data(|d| d.get_temp::<u8>(id)).unwrap_or_else(|| status["level"].as_u64().unwrap_or(100) as u8);
                let response = ui.add_enabled(ready,egui::Slider::new(&mut level,0..=100).suffix("%"));
                if ready && response.dragged() {
                    ui.data_mut(|d| d.insert_temp(id,level));
                } else {
                    ui.data_mut(|d| d.remove::<u8>(id));
                    if ready && (response.changed() || response.drag_stopped()) {
                        cmd = Some(json!({"action":"configure","level":level}));
                    }
                }
                for (seconds,label) in [(0,"Off"),(30,"30 s"),(60,"60 s"),(120,"120 s")] {
                    let selected = replay == seconds;
                    if ui.add_enabled(editable,egui::Button::selectable(selected,label)).clicked() && !selected {
                        cmd = Some(json!({"action":"configure","replay_seconds":seconds}));
                    }
                }
            });
            ui.small("Replay uses up to 256 MiB. Saving or changing replay length or audio clears the buffer.");
        });
    });
    cmd
}
