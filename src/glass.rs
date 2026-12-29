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
    pub fn new(window: Rect, expanded: bool, workspace: bool) -> Self {
        if expanded {
            return Self {
                window,
                stage: window,
                panes: [Rect::ZERO; 6],
                expanded,
            };
        }
        let narrow = workspace && window.width() < 1080.;
        let width = if narrow {
            62.
        } else {
            (window.width() * 0.204).clamp(214., 258.)
        };
        let sidebar = Rect::from_min_max(
            window.min + vec2(12., 34.),
            pos2(window.left() + width + 12., window.bottom() - 12.),
        );
        let stage = Rect::from_min_max(pos2(sidebar.right() + 12., window.top()), window.max);
        let mut panes = [Rect::ZERO; 6];
        panes[0] = sidebar;
        if workspace {
            panes[1] = Rect::from_min_max(stage.min + vec2(0., 34.), stage.max - vec2(12., 12.));
        } else {
            let y = stage.top() + 72.;
            panes[1] = Rect::from_center_size(pos2(stage.right() - 176., y), vec2(174., 42.));
            panes[2] = Rect::from_center_size(
                pos2(
                    stage.center().x,
                    stage.bottom() - (stage.height() * 0.135).clamp(90., 140.),
                ),
                vec2((stage.width() * 0.67).clamp(515., 590.), 74.),
            );
            panes[3] = Rect::from_center_size(pos2(stage.right() - 54., y), vec2(42., 42.));
        }
        Self {
            window,
            stage,
            panes,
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
    for workspace in [true, false] {
        for (w, h) in [(916., 650.), (1200., 814.), (1920., 1080.), (1024., 1300.)] {
            let screen = Rect::from_min_size(Default::default(), vec2(w, h));
            let layout = Layout::new(screen, false, workspace);
            for (i, r) in layout.panes.iter().enumerate() {
                if *r == Rect::ZERO {
                    continue;
                }
                assert!(screen.contains_rect(*r));
                assert!(
                    layout.panes[i + 1..]
                        .iter()
                        .all(|other| !r.intersects(*other))
                );
            }
            let full = Layout::new(screen, true, workspace);
            assert_eq!(full.stage, screen);
            assert_eq!(full.data(), [[0.; 4]; 6]);
            assert!(Layout::new(screen, false, workspace) == layout);
        }
    }
}
