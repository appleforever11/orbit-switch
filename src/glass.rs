//! Measure each surface once, in display points. The Metal mask, native
//! material views, fallback renderer and hit targets share this geometry.
use eframe::egui::{Rect, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub struct Layout {
    pub window: Rect,
    pub stage: Rect,
    pub panes: [Rect; 6],
    pub expanded: bool,
}
impl Layout {
    pub fn new(window: Rect, expanded: bool) -> Self {
        if expanded {
            return Self {
                window,
                stage: window,
                panes: [Rect::ZERO; 6],
                expanded,
            };
        }
        let width = (window.width() * 0.272).clamp(264., 348.);
        let sidebar = Rect::from_min_max(pos2(14., 35.), pos2(width + 14., window.bottom() - 14.));
        let stage = Rect::from_min_max(pos2(sidebar.right() + 10., 0.), window.max);
        let x = stage.center().x;
        let h = stage.height();
        let centered = |offset: f32, y: f32, w: f32, h: f32| {
            Rect::from_center_size(pos2(x + offset, y), vec2(w, h))
        };
        let top = centered(0., (h * 0.122).clamp(74., 112.), 398., 52.);
        let bar = centered(
            0.,
            h - (h * 0.169).clamp(114., 145.),
            (stage.width() * 0.61).clamp(444., 536.),
            76.,
        );
        let zoom = Rect::from_center_size(
            pos2(stage.right() - 37., stage.center().y - 13.),
            vec2(42., 132.),
        );
        let bottom = h - (h * 0.062).clamp(39., 56.);
        let options = centered(-79., bottom, 154., 38.);
        let flip = centered(83., bottom, 146., 38.);
        Self {
            window,
            stage,
            panes: [sidebar, top, bar, zoom, options, flip],
            expanded,
        }
    }
    pub fn data(&self) -> [[f32; 4]; 6] {
        self.panes.map(|r| {
            [
                r.center().x,
                r.center().y,
                r.width() * 0.5,
                r.height() * 0.5,
            ]
        })
    }
}
#[cfg(all(target_os = "macos", not(test)))]
mod appkit;
#[cfg(all(target_os = "macos", not(test)))]
pub use appkit::Material;
#[cfg(any(not(target_os = "macos"), test))]
pub struct Material;
#[cfg(any(not(target_os = "macos"), test))]
impl Material {
    pub fn new(_: &eframe::CreationContext<'_>, _: bool) -> Self {
        Self
    }
    pub fn sync(&mut self, _: Layout, _: u8) -> bool {
        false
    }
}
#[test]
fn panes_fit_and_detach_for_gallery() {
    for (w, h) in [(916., 650.), (1200., 814.), (1920., 1080.), (1024., 1300.)] {
        let screen = Rect::from_min_size(Default::default(), vec2(w, h));
        let layout = Layout::new(screen, false);
        for (i, r) in layout.panes.iter().enumerate() {
            assert!(screen.contains_rect(*r));
            assert!(
                layout.panes[i + 1..]
                    .iter()
                    .all(|other| !r.intersects(*other))
            );
        }
        let full = Layout::new(screen, true);
        assert_eq!(full.stage, screen);
        assert_eq!(full.data(), [[0.; 4]; 6]);
        assert!(Layout::new(screen, false) == layout);
    }
}
