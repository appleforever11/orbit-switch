use super::*;

pub(super) fn checks(u: &mut Ui, s: &Value) {
    let rev = s["revision"].as_u64().unwrap_or_default();
    let wireless = s["wifi_host"].is_string();
    let current = if wireless {
        s["wifi_full"] == true
    } else {
        matches!(rev,0x107|0x108) && s["combo"] == true
    };
    let service = if s["connected"] != true {
        "Waiting for receiver".into()
    } else if current {
        format!(
            "OrbitDrive 2.1 · {}",
            if wireless {
                if rev==6{"Wi-Fi protocol 6"}else{"Wi-Fi protocol 5"}
            } else {
                if rev==0x108{"USB 1.08"}else{"USB 1.07"}
            }
        )
    } else if wireless {
        format!("Wi-Fi protocol {rev} · Update for full files")
    } else {
        format!("USB revision {rev:04x} · Check companion")
    };
    u.horizontal_wrapped(|ui| {
        ui.strong("Connection check");
        ui.colored_label(if current { JADE } else { GOLD }, service);
    });
    let files = if s["card_checked"] == true {
        "Read/write verified"
    } else if current || (s["combo"] == true && s["legacy"] == false) {
        "Full card available"
    } else if s["wifi_files"] == true || s["combo"] == true {
        "Exchange only"
    } else {
        "Unavailable"
    };
    let audio = &s["studio"]["game_audio"];
    egui::Grid::new("connection-health")
        .num_columns(2)
        .spacing([22., 6.])
        .show(u, |ui| {
            for (title, value) in [
                (
                    "Picture",
                    if s["fresh"] == true {
                        "Live"
                    } else {
                        "Waiting for a frame"
                    },
                ),
                (
                    "Audio",
                    if audio["receiving"] == true {
                        "Receiving stereo PCM"
                    } else {
                        "Waiting for game sound"
                    },
                ),
                (
                    "Input",
                    if s["native_touch"] == true {
                        "Controller + touch supported"
                    } else if s["local_capable"] == true {
                        "Controller supported"
                    } else {
                        "Unavailable"
                    },
                ),
                ("Files", files),
            ] {
                ui.weak(title);
                ui.label(value);
                ui.end_row();
            }
        });
    let peak = if audio["receiving"] == true {
        audio["peak"].as_f64().unwrap_or(0.)
    } else {
        0.
    };
    u.add(
        egui::ProgressBar::new((peak / 32768.).clamp(0., 1.) as f32)
            .desired_height(6.)
            .fill(JADE),
    );
    if s["studio"]["recording"] == true {
        let dropped = s["studio"]["dropped"].as_u64().unwrap_or_default();
        u.colored_label(
            if dropped > 0 { GOLD } else { JADE },
            format!("Recording  ·  {dropped} encoder drops"),
        );
    }
    u.small("Input support is reported by the service. No buttons are sent.");
}
pub(super) fn chart(u: &mut Ui, net: &Value) {
    let Some(history) = net["history"].as_array().filter(|v| v.len() > 1) else {
        return;
    };
    u.small("Round trip in ms (green, 100 ms scale)   ·   Skipped frames (gold, 10 scale)");
    let (r, _) = u.allocate_exact_size(vec2(u.available_width(), 54.), Sense::hover());
    let p = u.painter();
    p.rect_filled(r, 6, Color32::from_black_alpha(52));
    for (column, scale, color) in [(0, 100., JADE), (1, 10., GOLD)] {
        let points = history
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let v = row[column].as_f64().unwrap_or(0.) as f32;
                pos2(
                    r.left() + i as f32 * r.width() / (history.len() - 1) as f32,
                    r.bottom() - 2. - (v / scale).min(1.) * (r.height() - 4.),
                )
            })
            .collect::<Vec<_>>();
        p.add(egui::Shape::line(points, Stroke::new(1.6_f32, color)));
    }
    if net["pace"].as_u64().unwrap_or(0) > 0 {
        u.colored_label(GOLD, "Transfer pacing active to protect live playback.");
    }
}
