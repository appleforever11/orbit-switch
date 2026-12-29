use super::*;

fn shared() -> Shared {
    let s = Arc::new(Inner::default());
    {
        let mut st = s.data.lock().unwrap();
        st.desktop_token = "receiver-one".into();
        st.background = true;
        st.connected = true;
        st.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(32, 24))));
    }
    s
}

fn call(s: &Shared, mut request: Value) -> Result<Value> {
    request["token"] = json!("receiver-one");
    Ok(serde_json::from_slice(&desktop_action(s, &request)?)?)
}

#[test]
fn desktop_requires_a_live_receiver_and_matching_token() {
    let s = shared();
    for token in ["", "another-receiver"] {
        let cmd = json!({"token":token, "action":"configure","level":12});
        assert!(desktop_action(&s, &cmd).is_err());
    }
    s.data.lock().unwrap().connected = false;
    assert!(call(&s, json!({"action":"configure","level":12})).is_err());
    let st = s.data.lock().unwrap();
    assert_eq!(st.studio.level, None);
    assert_eq!(st.access.mask, 0);
}

#[test]
fn local_settings_are_atomic_and_leave_agent_permissions_alone() {
    let s = shared();
    let prefs = json!({"action":"configure","game_audio":false,"level":52,"replay_seconds":30,"high_bitrate":true});
    let status = call(&s, prefs).unwrap();
    assert_eq!(status["game_audio_enabled"], false);
    assert_eq!(status["high_bitrate"], true);
    assert_eq!(status["level"], 52);
    assert_eq!(status["replay_seconds"], 30);
    assert_eq!(status["size"], json!([32, 24]));
    assert!(status.get("token").is_none());
    assert!(request(&s, "capture_status", &json!({})).is_err());
    assert!(request(&s, "save_replay", &json!({})).is_err());
    assert!(call(&s, json!({"action":"press","buttons":["A"]})).is_err());
    for cmd in [
        json!({"action":"configure","game_audio":true,"level":101}),
        json!({"action":"configure","high_bitrate":false,"replay_seconds":15}),
        json!({"action":"configure","level":-1}),
        json!({"action":"configure","game_audio":1}),
        json!({"action":"start_recording","max_seconds":0}),
        json!({"action":"start_recording","max_seconds":14401}),
        json!({"action":"start_recording","audio":true}),
        json!({"action":"capture_profile","profile":"unsupported"}),
    ] {
        assert!(call(&s, cmd).is_err());
    }
    let st = s.data.lock().unwrap();
    assert_eq!(st.studio.level, Some(52));
    assert!(st.studio.muted && st.studio.high);
    assert_eq!(st.studio.replay.seconds, 30);
    assert!(!st.armed && st.access.mask == 0 && st.access.epoch == 0);
}

#[test]
fn shared_snapshot_is_native_size_and_does_not_replace_movie_status() {
    let s = shared();
    s.data.lock().unwrap().studio.last = json!({"frames":40});
    let reply = call(&s, json!({"action":"save_screenshot"})).unwrap();
    let path = reply["file"].as_str().unwrap();
    let dims = image::image_dimensions(path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(dims, (32, 24));
    assert_eq!(reply["last"]["frames"], 40);
    s.data.lock().unwrap().frame = None;
    assert!(call(&s, json!({"action":"save_screenshot"})).is_err());
}

#[test]
fn local_and_agent_movies_preserve_ownership() {
    let s = shared();
    let (tx, _samples) = sync_channel(1);
    let (_done, finish) = std::sync::mpsc::channel();
    {
        let mut st = s.data.lock().unwrap();
        st.access.mask = VIEW | RECORD;
        st.studio.movie = Some(Movie {
            tx,
            start: Instant::now(),
            paused: None,
            limit: 300,
            export_us: None,
            dims: (32, 24),
            audio: false,
            agent: true,
            last: 0,
            drops: 0,
            path: PathBuf::new(),
            end: Arc::new(std::sync::atomic::AtomicI64::new(0)),
        });
        st.studio.finish = Some(finish);
    }
    for cmd in [
        json!({"action":"pause_recording"}),
        json!({"action":"stop_recording"}),
        json!({"action":"start_recording","audio":false}),
        json!({"action":"configure","level":3}),
        json!({"action":"capture_profile","profile":"720p30"}),
    ] {
        assert!(call(&s, cmd).is_err());
    }
    let status = call(&s, json!({"action":"capture_status"})).unwrap();
    assert_eq!(status["owner"], "agent");
    assert_eq!(status["paused"], false);
    s.data.lock().unwrap().studio.movie.as_mut().unwrap().agent = false;
    for op in ["pause_recording", "stop_recording"] {
        assert!(request(&s, op, &json!({})).is_err());
    }
    assert!(call(&s, json!({"action":"configure","high_bitrate":true})).is_err());
    assert_eq!(
        call(&s, json!({"action":"pause_recording"})).unwrap()["paused"],
        true
    );
    assert_eq!(
        call(&s, json!({"action":"resume_recording"})).unwrap()["paused"],
        false
    );
    assert_eq!(
        call(&s, json!({"action":"stop_recording"})).unwrap()["finishing"],
        true
    );
}

#[test]
fn changing_audio_clears_replay_but_an_invalid_setting_does_not() {
    let s = shared();
    call(&s, json!({"action":"configure","replay_seconds":60})).unwrap();
    let at = Instant::now() - Duration::from_secs(2);
    s.data
        .lock()
        .unwrap()
        .studio
        .replay
        .add(&[0; 16], true, false, at);
    assert!(
        call(
            &s,
            json!({"action":"configure","game_audio":false,"replay_seconds":40})
        )
        .is_err()
    );
    assert_eq!(
        call(&s, json!({"action":"capture_status"})).unwrap()["replay_ready"],
        true
    );
    assert_eq!(
        call(&s, json!({"action":"configure","game_audio":false})).unwrap()["replay_ready"],
        false
    );
    s.data.lock().unwrap().browser_busy = true;
    assert!(call(&s, json!({"action":"configure","level":10})).is_err());
}

#[test]
fn disconnect_clears_stream_state_and_preserves_pending_finalize() {
    let mut studio = Studio::default();
    let (tx, finish) = std::sync::mpsc::channel();
    studio.finish = Some(finish);
    studio.replay.seconds = 30;
    studio.packet(&[0; 16], true);
    studio.pcm(&[0, 1, 0, 1]);
    assert!(studio.audio_live() && studio.replay_audio());
    studio.disconnect();
    assert!(studio.active());
    assert!(!studio.audio_live() && !studio.replay_audio());
    assert_eq!(studio.replay.seconds, 0);
    assert!(studio.replay.packets.is_empty());
    tx.send(Ok(json!({"frames":12}))).unwrap();
    studio.poll();
    assert!(!studio.active());
    assert_eq!(studio.last["frames"], 12);
}
