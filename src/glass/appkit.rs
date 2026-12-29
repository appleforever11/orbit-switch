//! AppKit runs beneath the transparent winit surface. Only the material
//! samples the native backdrop. Labels and input remain in the Rust UI.
use super::Layout;
use objc2::{
    MainThreadMarker, MainThreadOnly, Message,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSGlassEffectContainerView,
    NSGlassEffectView, NSGlassEffectViewStyle, NSView, NSWindowOrderingMode,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_foundation::NSArray;
use objc2_quartz_core::{CAGradientLayer, CATransaction};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub struct Material(Option<Underlay>);
struct Underlay {
    view: Retained<NSView>,
    base: Retained<NSView>,
    gradient: Retained<CAGradientLayer>,
    container: Retained<NSGlassEffectContainerView>,
    panes: Vec<Retained<NSGlassEffectView>>,
    last: Option<(Layout, u8)>,
}
impl Material {
    pub fn new(cc: &eframe::CreationContext<'_>, enable: bool) -> Self {
        Self(if enable { Underlay::attach(cc) } else { None })
    }
    pub fn sync(&mut self, layout: Layout, lighting: u8) -> bool {
        let Some(native) = &mut self.0 else {
            return false;
        };
        if native.last != Some((layout, lighting)) {
            native.apply(layout, lighting);
            native.last = Some((layout, lighting));
        }
        !layout.expanded
    }
}
impl Underlay {
    fn attach(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        AnyClass::get(c"NSGlassEffectView")?;
        AnyClass::get(c"NSGlassEffectContainerView")?;
        let RawWindowHandle::AppKit(handle) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: eframe lends this window's live NSView on its UI thread.
        // Retain it for this instance only and detach our siblings on drop.
        let view = unsafe { (&*handle.ns_view.as_ptr().cast::<NSView>()).retain() };
        // SAFETY: the live view is owned by the same main-thread window.
        let parent = unsafe { view.superview() }?;
        let frame = view.frame();
        let base = NSView::initWithFrame(NSView::alloc(main), frame);
        let gradient = CAGradientLayer::new();
        gradient.setStartPoint(CGPoint::new(0.22, 1.));
        gradient.setEndPoint(CGPoint::new(0.78, 0.));
        base.setLayer(Some(&gradient));
        base.setWantsLayer(true);
        let container = NSGlassEffectContainerView::initWithFrame(
            NSGlassEffectContainerView::alloc(main),
            frame,
        );
        let host = NSView::initWithFrame(NSView::alloc(main), container.bounds());
        container.setContentView(Some(&host));
        container.setSpacing(0.);
        // SAFETY: Dark Aqua is present on every macOS version with glass.
        let appearance = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
        container.setAppearance(appearance.as_deref());
        let panes = (0..6)
            .map(|_| {
                let pane = NSGlassEffectView::initWithFrame(
                    NSGlassEffectView::alloc(main),
                    CGRect::default(),
                );
                pane.setStyle(NSGlassEffectViewStyle::Clear);
                host.addSubview(&pane);
                pane
            })
            .collect();
        parent.addSubview_positioned_relativeTo(&base, NSWindowOrderingMode::Below, Some(&view));
        parent.addSubview_positioned_relativeTo(
            &container,
            NSWindowOrderingMode::Below,
            Some(&view),
        );
        Some(Self {
            view,
            base,
            gradient,
            container,
            panes,
            last: None,
        })
    }
    fn apply(&self, layout: Layout, lighting: u8) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let frame = self.view.frame();
        self.base.setFrame(frame);
        self.container.setFrame(frame);
        self.container.setHidden(layout.expanded);
        self.base.setHidden(layout.expanded);
        if self.last.is_none_or(|(_, v)| v != lighting) {
            let palette = match lighting {
                0 => [0x12162e, 0x30305d, 0x543558, 0x181c39],
                1 => [0x081e35, 0x0b5063, 0x154783, 0x101e43],
                2 => [0x242b38, 0x485363, 0x505066, 0x1b2431],
                _ => [0x171c26, 0x263344, 0x3c323c, 0x1b1c25],
            };
            let colors = palette.map(|v: u32| {
                let channel = |shift: u32| f64::from((v >> shift) & 255) / 255.;
                CGColor::new_srgb(channel(16), channel(8), channel(0), 1.)
            });
            // SAFETY: CGColor is an Objective-C compatible Core Foundation
            // object. The array retains these colors and the layer copies it.
            let refs = colors
                .each_ref()
                .map(|v| unsafe { &*std::ptr::from_ref::<CGColor>(v).cast::<AnyObject>() });
            let stops = NSArray::from_slice(&refs);
            unsafe { self.gradient.setColors(Some(&stops)) };
        }
        let scale = frame.size.width / f64::from(layout.window.width());
        for (i, (pane, rect)) in self.panes.iter().zip(layout.panes).enumerate() {
            pane.setHidden(rect == eframe::egui::Rect::ZERO);
            let origin = CGPoint::new(
                f64::from(rect.left()) * scale,
                frame.size.height - f64::from(rect.bottom()) * scale,
            );
            let size = CGSize::new(
                f64::from(rect.width()) * scale,
                f64::from(rect.height()) * scale,
            );
            pane.setFrame(CGRect::new(origin, size));
            pane.setCornerRadius(if i == 0 || rect.height() > 100. {
                21. * scale
            } else {
                size.width.min(size.height) * 0.5
            });
        }
        CATransaction::commit();
    }
}
impl Drop for Underlay {
    fn drop(&mut self) {
        self.container.removeFromSuperview();
        self.base.removeFromSuperview();
    }
}
