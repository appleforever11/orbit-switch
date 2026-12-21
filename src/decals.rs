//! A resolution-independent drawing of the back print, measured from the
//! user's photographs. Only the generated mask is bound to the GPU.
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

fn word(mask: &mut Pixmap, word: &str, top: f32, x: f32, w: f32, h: f32) {
    let font = FontRef::try_from_slice(include_bytes!("../assets/Inter-Bold.ttf")).expect("Inter");
    let scale = PxScale::from(h * 1.38);
    let sf = font.as_scaled(scale);
    let step = w / word.len() as f32;
    for (i, ch) in word.chars().enumerate() {
        let id = sf.glyph_id(ch);
        let pos = point(
            x + step * (i as f32 + 0.5) - sf.h_advance(id) * 0.5,
            top + h,
        );
        let Some(out) = font.outline_glyph(id.with_scale_and_position(scale, pos)) else {
            continue;
        };
        let origin = out.px_bounds().min;
        let width = mask.width();
        let height = mask.height();
        out.draw(|u, v, a| {
            let px = u + origin.x as u32;
            let py = v + origin.y as u32;
            if px < width && py < height {
                let idx = ((py * width + px) * 4) as usize;
                mask.data_mut()[idx..idx + 4].fill((a * 255.) as u8);
            }
        });
    }
}

pub fn markings() -> Vec<u8> {
    let mut mask = Pixmap::new(2048, 1024).expect("label atlas");
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    for x in [0., 1024.] {
        let mut p = PathBuilder::new();
        p.move_to(407., 5.);
        p.line_to(248., 5.);
        p.cubic_to(106., 5., 5., 106., 5., 248.);
        p.line_to(5., 569.);
        p.cubic_to(5., 711., 106., 812., 248., 812.);
        p.line_to(407., 812.);
        p.close();
        p.move_to(334., 79.);
        p.line_to(249., 79.);
        p.cubic_to(151., 79., 79., 151., 79., 249.);
        p.line_to(79., 568.);
        p.cubic_to(79., 667., 150., 739., 249., 739.);
        p.line_to(334., 739.);
        p.close();
        p.push_circle(209., 251., 78.);
        p.move_to(477., 5.);
        p.line_to(581., 5.);
        p.cubic_to(725., 5., 826., 106., 826., 248.);
        p.line_to(826., 569.);
        p.cubic_to(826., 711., 725., 812., 581., 812.);
        p.line_to(477., 812.);
        p.close();
        p.push_circle(650., 449., 82.);
        let scale = if x == 0. { 0.657 } else { 0.707 };
        let tx = if x == 0. { 2. } else { 1243. };
        mask.fill_path(
            &p.finish().unwrap(),
            &paint,
            FillRule::EvenOdd,
            Transform::from_row(scale, 0., 0., scale, tx, 1.),
            None,
        );
    }
    let mut digit = PathBuilder::new();
    digit.move_to(585., 108.);
    digit.cubic_to(647., 36., 715., 2., 804., 2.);
    digit.cubic_to(925., 2., 1001., 77., 1001., 179.);
    digit.cubic_to(1001., 251., 965., 305., 898., 360.);
    digit.line_to(831., 415.);
    digit.line_to(1014., 415.);
    digit.line_to(1014., 534.);
    digit.line_to(600., 534.);
    digit.line_to(600., 428.);
    digit.line_to(797., 260.);
    digit.cubic_to(851., 215., 865., 181., 840., 148.);
    digit.cubic_to(805., 103., 735., 126., 667., 197.);
    digit.close();
    mask.fill_path(
        &digit.finish().unwrap(),
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    for x in [0., 1024.] {
        word(&mut mask, "NINTENDO", 644., x + 29., 967., 104.);
        word(&mut mask, "SWITCH", 799., x + 17., 992., 168.);
    }
    mask.take()
}
