//! Local theme editor. The console preview and the hbmenu theme use separate
//! export formats. The editor never opens a USB or filesystem service.
use super::*;
use crate::themes::{self, STYLES};
use image::RgbaImage;
use rfd::FileDialog;

struct Preview {
    wallpaper: Arc<RgbaImage>,
    screen: Arc<RgbaImage>,
    texture: TextureHandle,
}

pub(super) struct Editor {
    style: usize,
    accent: themes::Color,
    shade: u8,
    photo: Option<RgbaImage>,
    name: String,
    show_home: bool,
    preview: Option<Preview>,
    dirty: bool,
    message: Result<String, String>,
    busy: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            style: 0,
            accent: STYLES[0].accent,
            shade: 22,
            photo: None,
            name: STYLES[0].name.into(),
            show_home: true,
            preview: None,
            dirty: false,
            message: Ok(String::new()),
            busy: false,
        }
    }
}

impl Editor {
    fn refresh(&mut self) {
        self.dirty = true;
        self.message = Ok(String::new());
    }

    fn choose(&mut self, i: usize) {
        if self.name == STYLES[self.style].name {
            self.name = STYLES[i].name.into();
        }
        self.style = i;
        self.accent = STYLES[i].accent;
        self.refresh();
    }

    pub(super) fn imported(&mut self, photo: Result<RgbaImage, String>) {
        self.busy = false;
        match photo {
            Ok(photo) => {
                self.photo = Some(photo);
                self.shade = 36;
                self.name = "My Orbit".into();
                self.refresh();
                self.message = Ok("Imported the background only.".into());
            }
            Err(e) => self.message = Err(e),
        }
    }

    pub(super) fn saved(&mut self, result: Result<String, String>) {
        self.busy = false;
        self.message = result;
    }

    // The texture, gallery and exported bitmap always represent the same pixels.
    // The ZIP uses the wallpaper alone, even when sample tiles are visible.
    fn render(&mut self, ctx: &Context) -> &Preview {
        if self.dirty {
            self.preview = None;
            self.dirty = false;
        }
        self.preview.get_or_insert_with(|| {
            let wallpaper = Arc::new(themes::background(
                STYLES[self.style],
                self.photo.as_ref(),
                self.shade,
            ));
            let screen = if self.show_home {
                Arc::new(themes::home(&wallpaper, self.accent))
            } else {
                Arc::clone(&wallpaper)
            };
            let image = ColorImage::from_rgba_unmultiplied(
                [themes::WIDTH as usize, themes::HEIGHT as usize],
                screen.as_raw(),
            );
            let texture = ctx.load_texture("theme-preview", image, TextureOptions::LINEAR);
            Preview {
                wallpaper,
                screen,
                texture,
            }
        })
    }

    fn image(&mut self, ui: &mut Ui, can_preview: bool) -> bool {
        let mut model = false;
        ui.horizontal_wrapped(|ui| {
            for (home, title) in [(true, "HOME concept"), (false, "Wallpaper")] {
                if ui
                    .selectable_value(&mut self.show_home, home, title)
                    .changed()
                {
                    self.refresh();
                }
            }
            model = ui
                .add_enabled(can_preview, Button::new("View in 3D"))
                .on_hover_text("Use this image in the gallery. Press T to return to Themes.")
                .on_disabled_hover_text("Wait for the gallery image to finish loading")
                .clicked();
        });
        // Avoid rebuilding a 720p background for every dragged slider position.
        let texture = if self.dirty
            && ui.input(|i| i.pointer.any_down())
            && let Some(previous) = &self.preview
        {
            previous.texture.id()
        } else {
            self.render(ui.ctx()).texture.id()
        };
        let width = ui.available_width();
        ui.add(Image::new((texture, vec2(width, width * 9. / 16.))).corner_radius(12));
        note(
            ui,
            "The HOME concept uses sample tiles. The exported ZIP styles hbmenu. Your console’s HOME screen stays unchanged.",
        );
        model
    }

    fn controls(&mut self, ui: &mut Ui) -> bool {
        ui.label(RichText::new("Palette").font(bold(15.)));
        for (i, palette) in STYLES.iter().enumerate() {
            let (rect, res) =
                ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
            if res.clicked() {
                self.choose(i);
            }
            let selected = i == self.style;
            let fill = if selected || res.hovered() || res.has_focus() {
                CARD
            } else {
                SOFT
            };
            ui.painter().rect_filled(rect, 10, fill);
            for (j, color) in [palette.dark, palette.glow, palette.accent]
                .into_iter()
                .enumerate()
            {
                ui.painter().circle_filled(
                    rect.left_center() + vec2(18. + j as f32 * 13., 0.),
                    8.,
                    rgb(color),
                );
            }
            txt(
                ui.painter(),
                rect.left_center() + vec2(65., 0.),
                Align2::LEFT_CENTER,
                palette.name,
                15.,
                INK,
                true,
            );
            if selected {
                icon(
                    ui.painter(),
                    rect.right_center() - vec2(21., 0.),
                    "circle-check",
                    19.,
                    rgb(palette.accent),
                );
            }
            res.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, palette.name)
            });
        }
        ui.horizontal(|ui| {
            ui.label("Accent");
            if ui.color_edit_button_srgb(&mut self.accent).changed() {
                self.refresh();
            }
            let [r, g, b] = self.accent;
            ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
        });
        ui.horizontal(|ui| {
            ui.label("Shade");
            ui.spacing_mut().slider_width = 106.;
            if ui
                .add(Slider::new(&mut self.shade, 0..=80).suffix("%"))
                .changed()
            {
                self.refresh();
            }
        });
        let import = ui
            .horizontal_wrapped(|ui| {
                let import = ui.button("Import artwork…").clicked();
                if self.photo.is_some() && ui.button("Clear").clicked() {
                    self.photo = None;
                    if self.name == "My Orbit" {
                        self.name = STYLES[self.style].name.into();
                    }
                    self.shade = 22;
                    self.refresh();
                }
                import
            })
            .inner;
        note(ui, "PNG, JPEG or ZIP-based .nxtheme");
        ui.label(RichText::new("Theme name").font(bold(15.)));
        if ui
            .add(
                TextEdit::singleline(&mut self.name)
                    .desired_width(ui.available_width())
                    .char_limit(36),
            )
            .changed()
        {
            self.message = Ok(String::new());
        }
        import
    }

    fn layout(&mut self, ui: &mut Ui, can_preview: bool) -> (bool, bool) {
        let mut model = false;
        let mut import = false;
        let width = ui.available_width();
        if width >= 680. {
            ui.spacing_mut().item_spacing.x = 20.;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.;
                    ui.set_width(width - 272.);
                    model = self.image(ui, can_preview);
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.;
                    ui.set_width(252.);
                    import = self.controls(ui);
                });
            });
        } else {
            model = self.image(ui, can_preview);
            import = self.controls(ui);
        }
        if self.dirty && !ui.input(|i| i.pointer.any_down()) {
            ui.ctx().request_repaint();
        }
        (model, import)
    }
}

impl App {
    pub(super) fn show_theme_model(&mut self) {
        let screen = self.editor.render(&self.ui_ctx).screen.as_ref().clone();
        self.studio.wallpaper(Some(screen));
        self.prefs.display = true;
        self.reset();
        self.leave_panel();
    }

    fn export_theme(&mut self, hbmenu: bool) {
        let name = self.editor.name.trim().to_owned();
        let (suffix, file) = if hbmenu {
            if let Err(e) = themes::validate_name(&name) {
                self.editor.message = Err(e.to_string());
                return;
            }
            ("zip", format!("{name}.zip"))
        } else {
            ("bmp", "Preview.bmp".into())
        };
        let Some(mut path) = FileDialog::new()
            .set_file_name(file)
            .add_filter(suffix, &[suffix])
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(suffix);
        }
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(suffix))
        {
            self.editor.message = Err(format!("Choose a file ending in .{suffix}"));
            return;
        }
        self.editor.busy = true;
        self.editor.message = Ok(String::new());
        let accent = self.editor.accent;
        let preview = self.editor.render(&self.ui_ctx);
        let pixels = Arc::clone(if hbmenu {
            &preview.wallpaper
        } else {
            &preview.screen
        });
        self.background(move || {
            let bytes = if hbmenu {
                themes::hb_zip(&name, &pixels, accent)
            } else {
                themes::preview_bmp(&pixels)
            };
            Message::ThemeSaved(
                bytes
                    .and_then(|bytes| themes::save_new(&path, &bytes))
                    .map(|()| format!("Saved {}", path.display()))
                    .map_err(|e| e.to_string()),
            )
        });
    }

    pub(super) fn theme_panel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 8.;
        let mut model = false;
        let mut import = false;
        let mut save = None;
        let editor = &mut self.editor;
        ui.add_enabled_ui(!editor.busy, |ui| {
            (model, import) = editor.layout(ui, !self.browser.loading);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if panels::primary(ui, "Export hbmenu ZIP…") {
                    save = Some(true);
                }
                if ui.button("Save preview BMP…").clicked() {
                    save = Some(false);
                }
            });
            ui.collapsing("How to use the files", |ui| {
                note(ui, "Keep the ZIP intact in /config/nx-hbmenu/themes/ and press − in hbmenu to choose a theme.");
                note(ui, "To view a custom image in Orbit, copy Preview.bmp to /switch/OrbitThemes/ on the card. Back up earlier previews first. Press A on the Orbit dashboard and use L or R to cycle images.");
            });
        });
        if editor.busy {
            ui.spinner();
        }
        match &editor.message {
            Ok(msg) if !msg.is_empty() => {
                ui.colored_label(OK, msg);
            }
            Err(msg) => {
                ui.colored_label(CORAL, msg);
            }
            _ => {}
        }
        if import
            && let Some(path) = FileDialog::new()
                .add_filter("Artwork", &["jpg", "jpeg", "png", "nxtheme"])
                .pick_file()
        {
            self.editor.busy = true;
            self.editor.message = Ok(String::new());
            self.background(move || {
                Message::ThemePhoto(themes::import(&path).map_err(|e| e.to_string()))
            });
        }
        if model {
            self.show_theme_model();
        } else if let Some(hbmenu) = save {
            self.export_theme(hbmenu);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_tracks_edits_without_baking_sample_tiles_into_the_wallpaper() {
        let ctx = Context::default();
        let mut editor = Editor::default();
        let first = editor.render(&ctx);
        let wallpaper = Arc::clone(&first.wallpaper);
        let screen = Arc::clone(&first.screen);
        assert_ne!(wallpaper[(71, 59)], screen[(71, 59)]);
        assert!(Arc::ptr_eq(&editor.render(&ctx).screen, &screen));

        editor.show_home = false;
        editor.refresh();
        let second = editor.render(&ctx);
        assert!(Arc::ptr_eq(&second.wallpaper, &second.screen));
        assert_eq!(second.screen, wallpaper);
        editor.name = "Custom".into();
        editor.choose(1);
        assert_eq!(editor.name, "Custom");
        assert_ne!(editor.render(&ctx).screen[(42, 38)], wallpaper[(42, 38)]);
        editor.busy = true;
        editor.imported(Err("Unreadable artwork".into()));
        assert!(editor.message.is_err() && !editor.busy && !editor.dirty);
        assert_eq!(editor.name, "Custom");
    }

    #[test]
    fn editor_fits_compact_and_wide_views() {
        let ctx = Context::default();
        ui::set_style(&ctx);
        let mut editor = Editor::default();
        for width in [396., 680., 980.] {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width + 40., 1200.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let start = ui.cursor().left();
                    let mut ui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, 1100.)))
                            .layout(Layout::top_down(Align::Min)),
                    );
                    assert_eq!(editor.layout(&mut ui, true), (false, false));
                    let used = ui.min_rect().right() - start;
                    assert!(used <= width + 1., "Editor needs {used} points at {width}");
                });
            });
        }
    }
}
