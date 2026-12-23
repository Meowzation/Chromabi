//! Design tokens and widgets shared with MabiOverlay: dark HIG colors, glass
//! cards over a soft accent glow, a sliding segmented control and switches.
//! Everything is painted with egui primitives.
use eframe::egui::{self, epaint, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind};

/// Dye pink, from Kiv's madye favorites.
pub const ACCENT: Color32 = Color32::from_rgb(0xFB, 0xB1, 0xAD);

pub const BASE: Color32 = Color32::from_rgb(11, 11, 13);
pub const LABEL: Color32 = Color32::from_rgb(245, 245, 247);
/// HIG secondary label (≈ rgba(235,235,245,.6) on the base).
pub const LABEL_2: Color32 = Color32::from_rgb(152, 152, 159);
/// HIG tertiary label (≈ rgba(235,235,245,.3) on the base).
pub const LABEL_3: Color32 = Color32::from_rgb(86, 86, 92);
pub const GREEN: Color32 = Color32::from_rgb(48, 209, 88);
pub const RED: Color32 = Color32::from_rgb(255, 69, 58);
pub const ORANGE: Color32 = Color32::from_rgb(255, 159, 10);

pub const fn white(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}
/// Glass card fill: rgba(36,36,40,.62).
pub const GLASS_FILL: Color32 = Color32::from_rgba_premultiplied(22, 22, 25, 158);
pub const GLASS_EDGE: Color32 = white(22);
pub const GLASS_SHINE: Color32 = white(26);
/// HIG fill for controls: rgba(118,118,128,.24).
pub const FILL: Color32 = Color32::from_rgba_premultiplied(28, 28, 31, 61);
pub const FILL_HOVER: Color32 = Color32::from_rgba_premultiplied(42, 42, 46, 92);

#[cfg(test)]
pub fn parse_hex(s: &str) -> Option<Color32> {
    let digits = s.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
/// White text on the accent, as Apple does on system blue, unless white drops
/// below 3:1 (the floor for button-weight text); then near-black.
pub fn on_accent(accent: Color32) -> Color32 {
    if contrast(Color32::WHITE, accent) >= 3.0 {
        Color32::WHITE
    } else {
        Color32::from_rgb(18, 18, 20)
    }
}
pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0., 1.) * 255.) as u8)
}

/// Window backdrop: near-black base with two soft accent glows.
pub fn paint_backdrop(painter: &egui::Painter, rect: Rect, accent: Color32) {
    painter.rect_filled(rect, 0., BASE);
    let r = rect.width().max(rect.height());
    glow(
        painter,
        rect.left_top() + egui::vec2(rect.width() * 0.22, r * 0.02),
        r * 0.62,
        with_alpha(accent, 0.34),
    );
    glow(
        painter,
        rect.right_bottom() + egui::vec2(-rect.width() * 0.12, -r * 0.05),
        r * 0.55,
        with_alpha(accent, 0.18),
    );
}
/// Radial gradient: a triangle fan from a coloured centre to a clear rim.
fn glow(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32) {
    let mut mesh = epaint::Mesh::default();
    let rings = [(0.0, 1.0), (0.35, 0.62), (0.65, 0.25), (1.0, 0.0)];
    let segments = 64;
    for (ring, (t, a)) in rings.iter().enumerate() {
        for s in 0..segments {
            let ang = s as f32 / segments as f32 * std::f32::consts::TAU;
            let p = center + egui::vec2(ang.cos(), ang.sin()) * radius * *t;
            mesh.colored_vertex(p, color.gamma_multiply(*a));
        }
        if ring > 0 {
            let (o, i) = ((ring as u32) * segments, ((ring - 1) as u32) * segments);
            for s in 0..segments {
                let n = (s + 1) % segments;
                mesh.add_triangle(i + s, o + s, o + n);
                mesh.add_triangle(i + s, o + n, i + n);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Glass surface: translucent fill, hairline edge, top highlight.
pub fn glass_shape(
    rect: Rect,
    radius: f32,
    fill: Color32,
    edge: Color32,
    shine: Color32,
) -> egui::Shape {
    let inset = radius.min(rect.width() / 2.);
    egui::Shape::Vec(vec![
        egui::Shape::Rect(epaint::RectShape::new(
            rect,
            radius,
            fill,
            Stroke::new(1., edge),
            StrokeKind::Inside,
        )),
        egui::Shape::hline(
            (rect.left() + inset)..=(rect.right() - inset),
            rect.top() + 1.,
            Stroke::new(1., shine),
        ),
    ])
}

/// A glass card with a title, like Midir's settings panels. The background
/// slot is reserved first so the glass is painted underneath the content.
pub fn card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    let slot = ui.painter().add(egui::Shape::Noop);
    let rect = egui::Frame::new()
        .inner_margin(16.)
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(0.));
            ui.label(egui::RichText::new(title).size(16.).color(LABEL));
            ui.add_space(2.);
            body(ui);
        })
        .response
        .rect;
    ui.painter().set(
        slot,
        glass_shape(rect, 14., GLASS_FILL, GLASS_EDGE, GLASS_SHINE),
    );
    ui.add_space(8.);
}

/// Segmented control with a pill that slides to the selected segment. Returns
/// the segment clicked this frame (even if it was already selected).
pub fn segmented(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    selected: usize,
    labels: &[&str],
) -> Option<usize> {
    let id = ui.make_persistent_id(id_salt);
    let font = FontId::proportional(13.);
    let pad = 2.;
    let h = 28.;
    let seg_w = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).into(), font.clone(), LABEL)
                .size()
                .x
        })
        .fold(0_f32, f32::max)
        + 28.;
    let seg_w = seg_w.max(72.);
    let width = seg_w * labels.len() as f32 + pad * 2.;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h + pad * 2.), Sense::hover());
    let painter = ui.painter_at(rect.expand(2.));
    let radius = rect.height() / 2.;
    painter.rect(
        rect,
        radius,
        white(14),
        Stroke::new(1., GLASS_EDGE),
        StrokeKind::Inside,
    );
    let target = rect.left() + pad + seg_w * selected.min(labels.len().saturating_sub(1)) as f32;
    let x = ui
        .ctx()
        .animate_value_with_time(id.with("pill"), target, 0.18);
    let pill = Rect::from_min_size(egui::pos2(x, rect.top() + pad), egui::vec2(seg_w, h));
    painter.add(
        epaint::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(90),
        }
        .as_shape(pill, CornerRadius::same((h / 2.) as u8)),
    );
    painter.rect_filled(pill, h / 2., white(42));
    painter.hline(
        (pill.left() + h / 2.)..=(pill.right() - h / 2.),
        pill.top() + 0.5,
        Stroke::new(1., white(56)),
    );
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            egui::pos2(rect.left() + pad + seg_w * i as f32, rect.top() + pad),
            egui::vec2(seg_w, h),
        );
        let response = ui.interact(seg, id.with(i), Sense::click());
        if response.clicked() {
            clicked = Some(i);
        }
        let color = if i == selected {
            LABEL
        } else if response.hovered() {
            Color32::from_rgb(210, 210, 215)
        } else {
            LABEL_2
        };
        painter.text(
            seg.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            font.clone(),
            color,
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, i == selected, *label)
        });
    }
    clicked
}

/// iOS-style switch: grey capsule off, green on, white thumb.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let size = egui::vec2(38., 22.);
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(15.), LABEL);
    let total = egui::vec2(size.x + 10. + galley.size().x, size.y.max(galley.size().y));
    let (rect, mut response) = ui.allocate_exact_size(total, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.15);
    let track = Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - size.y / 2.), size);
    let off = Color32::from_rgb(57, 57, 61);
    let fill = lerp_color(off, GREEN, t);
    let p = ui.painter();
    p.rect_filled(track, size.y / 2., fill);
    let cx = egui::lerp((track.left() + 11.)..=(track.right() - 11.), t);
    p.circle_filled(
        egui::pos2(cx, track.center().y + 0.6),
        9.5,
        Color32::from_black_alpha(60),
    );
    p.circle_filled(egui::pos2(cx, track.center().y), 9., Color32::WHITE);
    p.galley(
        egui::pos2(track.right() + 10., rect.center().y - galley.size().y / 2.),
        galley,
        LABEL,
    );
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *on, label));
    response
}
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Filled accent button for the one primary action in a group.
pub fn primary_button(ui: &mut egui::Ui, accent: Color32, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(on_accent(accent)))
            .fill(accent)
            .stroke(Stroke::NONE),
    )
}

/// Apply the tokens to egui's built-in widgets (buttons, fields, sliders).
pub fn apply_visuals(v: &mut egui::Visuals, accent: Color32) {
    v.override_text_color = Some(LABEL);
    v.weak_text_color = Some(LABEL_2);
    v.window_fill = Color32::from_rgb(30, 30, 33);
    v.window_stroke = Stroke::new(1., white(28));
    v.window_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = Color32::from_rgba_premultiplied(0, 0, 0, 90);
    v.faint_bg_color = white(8);
    v.selection.bg_fill = with_alpha(accent, 0.55);
    v.selection.stroke = Stroke::new(1., accent);
    v.hyperlink_color = accent;
    v.warn_fg_color = ORANGE;
    v.error_fg_color = Color32::from_rgb(255, 105, 97);
    v.text_edit_bg_color = Some(Color32::from_rgba_premultiplied(0, 0, 0, 90));
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(8);
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1., LABEL);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., white(18));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1., LABEL_2);
    v.widgets.inactive.bg_fill = FILL;
    v.widgets.inactive.weak_bg_fill = FILL;
    v.widgets.inactive.bg_stroke = Stroke::new(1., white(14));
    v.widgets.hovered.bg_fill = FILL_HOVER;
    v.widgets.hovered.weak_bg_fill = FILL_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1., white(30));
    v.widgets.active.bg_fill = with_alpha(accent, 0.45);
    v.widgets.active.weak_bg_fill = with_alpha(accent, 0.45);
    v.widgets.active.bg_stroke = Stroke::new(1., accent);
    v.widgets.open.bg_fill = FILL_HOVER;
    v.widgets.open.weak_bg_fill = FILL_HOVER;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accent_text_and_hex() {
        assert_eq!(parse_hex("#0A84FF"), Some(Color32::from_rgb(10, 132, 255)));
        assert!(parse_hex("#0a84f").is_none() && parse_hex("0a84ff").is_none());
        assert_eq!(on_accent(parse_hex("#0a84ff").unwrap()), Color32::WHITE);
        assert_ne!(on_accent(ACCENT), Color32::WHITE);
        assert_ne!(on_accent(parse_hex("#fbb1ad").unwrap()), Color32::WHITE);
        // Secondary label on the base meets 4.5:1.
        assert!(
            contrast(LABEL_2, BASE) >= 4.5,
            "{}",
            contrast(LABEL_2, BASE)
        );
    }
}
