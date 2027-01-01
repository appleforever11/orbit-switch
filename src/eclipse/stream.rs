use super::*;
#[derive(Default)]
pub(super) struct Controls {
    pub open: bool,
    auto: bool,
    adaptive: bool,
    sync: bool,
    profile: Option<u8>,
    buffer: u32,
    delay: u32,
    pub search: Option<std::sync::mpsc::Receiver<anyhow::Result<String>>>,
}
impl Controls {
    pub fn init(&mut self, s: &Value) {
        let net = &s["network"];
        self.auto = net["auto"] == true;
        self.sync = net["sync"] == true;
        self.adaptive = net["adaptive"] == true;
        self.profile = net["preset"].as_u64().map(|i| i as u8);
        self.buffer = net["buffer"].as_u64().unwrap_or(100) as u32;
        self.delay = net["delay"].as_u64().unwrap_or(0) as u32;
        self.open = true;
    }
    pub fn find(&mut self, ctx: &Context) {
        if self.search.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.search = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::dockless::discover());
            ctx.request_repaint();
        });
    }
}
fn metric(v: &Value, unit: &str) -> String {
    v.as_f64()
        .map(|v| format!("{v:.1} {unit}"))
        .unwrap_or_else(|| "—".to_owned())
}
impl App {
    pub(super) fn stream_settings(&mut self, ctx: &Context, s: &Value) {
        let net = &s["network"];
        let status = &s["studio"];
        let wireless = s["wifi_host"].is_string();
        let enabled = s.is_object() && !running_capture(status) && !self.bench.eclipse_pending();
        let mut cmd = None;
        let mut setup = false;
        let mut probe = false;
        let issue = self.bench.eclipse_issue().to_owned();
        let c = &mut self.eclipse.stream;
        let modal=Modal::new(Id::new("stream-settings")).area(Modal::default_area(Id::new("stream-settings")).fade_in(false)).frame(Frame::new().fill(Color32::from_rgb(30,30,45)).corner_radius(20).inner_margin(22)).show(ctx,|ui|{
      ui.set_width(504.);
      ui.set_min_height((ctx.content_rect().height()-112.).clamp(280.,630.));
      ui.horizontal(|ui|{
        ui.heading("Stream settings");
        ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.button("Close").clicked(){c.open=false;}});
      });
      ui.separator();
      ScrollArea::vertical().auto_shrink([false,false]).max_height((ctx.content_rect().height()-192.).clamp(180.,555.)).show(ui,|u|{
        u.spacing_mut().item_spacing.y=9.;
        health::checks(u,s);
        if s["wifi_full"]==true || s["revision"]==0x107 || s["revision"]==0x108{
            u.small("Optional test creates a 32-byte temporary file, reads it back and removes it.");
            if u.add_enabled(enabled&&status["busy"]!=true,Button::new("Run temporary file test")).clicked(){probe=true;}
            if !issue.is_empty(){u.colored_label(GOLD,&issue);}
        }
        u.separator();
        u.horizontal(|u|{
           u.colored_label(if s["fresh"]==true {JADE}else{GOLD},if wireless{"WI-FI"}else{"USB-C"});
           u.label(format!("{} × {}    ·    {} fps    ·    {}",status["size"][0].as_u64().unwrap_or(0),status["size"][1].as_u64().unwrap_or(0),status["fps"].as_u64().unwrap_or(0),metric(&status[if wireless{"wifi_mbps"}else{"usb_mbps"}],"Mb/s")));
        });
        u.label(format!("Network RTT  {}       Image decode  {}",metric(&net["rtt"],"ms"),metric(&net["decode"],"ms")));
        u.label(format!("{} decoded frames    ·    {} skipped    ·    {} gaps over 180 ms",net["frames"].as_u64().unwrap_or(0),net["skips"].as_u64().unwrap_or(0),net["stalls"].as_u64().unwrap_or(0)));
        u.small("Skips count local preview frames. A gap can also be a static picture.");
        if wireless{
            if let Some(signal)=net["signal"].as_i64(){u.label(format!("Computer Wi-Fi signal   {signal} dBm"));}
            health::chart(u,net);
            let rtt=net["rtt"].as_f64();
            let label=match rtt {Some(t) if t < 15.=>"Excellent",Some(t) if t<45.=>"Good",Some(_)=>"High delay",None=>"Measuring"};
            u.colored_label(if rtt.is_some_and(|v|v<45.){JADE}else{GOLD},format!("Link quality by RTT   ·   {label}    /    {} audio queue drops",net["audio_drops"].as_u64().unwrap_or(0)));
        }
        u.separator();
        if wireless && net["usb_standby"]==true{u.colored_label(JADE,"USB cable detected · Choose USB-C or enable Auto switch.");}
        u.checkbox(&mut c.auto,"Auto switch   ·   Prefer USB-C when connected");
        u.small("Waits for an idle connection before switching. Returns to paired Wi-Fi if USB is unavailable. Manual selection turns Auto off.");
        u.label(RichText::new("Wireless quality").color(GOLD).strong());
        u.horizontal(|u|{
            for(i,label) in ["Performance","Balanced","Quality"].iter().enumerate(){
                u.selectable_value(&mut c.profile,Some(i as u8),*label);
            }
        });
        u.checkbox(&mut c.adaptive,"Adapt bitrate up to the selected quality");
        if c.adaptive{
            if c.profile.is_none(){c.profile=Some(1);}
            let bitrate=match net["effective"].as_u64(){Some(0)=>"5",Some(1)=>"10",Some(2)=>"16",_=>"—"};
            u.small(format!("Current target  {bitrate} Mb/s. Quality changes pause during recording."));
        }
        u.horizontal_wrapped(|u|{
            if u.button("Low latency").clicked(){c.profile=Some(0);c.buffer=50;c.delay=0;c.adaptive=false;c.sync=false;}
            if u.button("Recording quality").clicked(){c.profile=Some(2);c.buffer=140;c.delay=0;c.adaptive=false;c.sync=true;}
        });
        u.small(match c.profile{Some(0)=>"720p HOME • 5 Mb/s game target • lighter decoding",Some(1)=>"720p HOME • 10 Mb/s game target",Some(2)=>"1080p HOME • 16 Mb/s game target",_=>"The plugin’s current settings are in use."});
        if net["v3"]!=true{u.colored_label(GOLD,"New OrbitDrive required for discovery and encoder presets.");}
        u.separator();
        u.strong("Audio sync");
        u.add(Slider::new(&mut c.buffer,40..=220).step_by(10.).suffix(" ms").text("Playback buffer"));
        u.checkbox(&mut c.sync,"Estimate audio delay from video decode time");
        if !c.sync{u.add(Slider::new(&mut c.delay,0..=250).step_by(10.).suffix(" ms").text("Extra audio delay"));}
        else{u.small(format!("Estimated extra delay  {} ms",net["sync_delay"].as_u64().unwrap_or(0)));}
        u.small("Increase the buffer for uneven audio. Add delay if sound leads the picture.");
        u.horizontal(|u|{
            if u.button("Reset audio").clicked(){c.buffer=100;c.delay=0;c.sync=false;}
                    });
        if !enabled{u.small("Start the receiver and finish any recording or transfer to apply changes.");}
        u.separator();
        u.checkbox(&mut self.eclipse.control.physical,"Forward a connected game controller");
        u.small("Choose Touch or Control in Live Control to begin. Face buttons follow the Switch layout. Esc releases input.");
        if u.button("Switch 2 setup…").clicked(){setup=true;c.open=false;}
      });
      ui.separator();
      if ui.add_sized([ui.available_width(),35.],Button::new("Apply stream settings").fill(if enabled{Color32::from_rgb(75,79,126)}else{Color32::DARK_GRAY})).clicked() && enabled{
         cmd=Some(json!({"action":"stream_settings","auto":c.auto,"adaptive":c.adaptive,"sync":c.sync,"preset":c.profile,"buffer":c.buffer,"delay":c.delay}));
         c.open=false;
      }
    });
        if modal.should_close() {
            c.open = false;
        }
        if probe {
            self.bench.eclipse_send(ctx, json!({"action":"probe"}));
        }
        if setup {
            self.eclipse_to(Some(Panel::Live));
            self.eclipse.pairing.open = self.panel == Some(Panel::Live);
        }
        if let Some(v) = cmd {
            self.bench.eclipse_send(ctx, v);
        }
    }
}
fn running_capture(s: &Value) -> bool {
    s["recording"] == true || s["finishing"] == true
}
