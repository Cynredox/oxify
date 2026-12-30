//! Responsive, accessible choices supplied by Spotify.
use crate::*;

pub(super) fn signal_chips(
    ui: &mut Ui,
    uri: &str,
    options: &[(String, String)],
    selected: &[String],
    enabled: bool,
) -> Option<String> {
    if options.is_empty() {
        return None;
    }
    const SIZE: f32 = 12.5;
    const HEIGHT: f32 = 30.;
    const GAP: f32 = 8.;
    let full = ui.available_width().max(0.);
    let widths: Vec<_> = options
        .iter()
        .map(|(_, label)| (ui.ctx.measure(label, SIZE, Weight::Semibold).x + 24.).min(full))
        .collect();
    let places = flow(&widths, GAP, full);
    let mut area = row(ui, HEIGHT);
    let mut line = 0;
    let mut clicked = None;
    for (((identifier, label), width), (x, next_line)) in options.iter().zip(widths).zip(places) {
        if next_line != line {
            ui.space(GAP);
            area = row(ui, HEIGHT);
            line = next_line;
        }
        let a = sub(area, x, 0., width, HEIGHT);
        let on = selected.contains(identifier);
        let pressed = ui.add_enabled(enabled, |ui| {
            let id = ui.make_id(("weekly-signal", uri, identifier));
            let response = ui.interact(id, a, Sense::Click);
            if ui.enabled {
                ui.ctx.focusable(id);
            }
            if let Some(node) = ui.access(id, rust_glass::accessibility::Role::Button, a) {
                node.label(label).selected(on);
            }
            if response.hovered {
                ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                if width < ui.ctx.measure(label, SIZE, Weight::Semibold).x + 24. {
                    tooltip(ui.ctx, id, a, label);
                }
            }
            let hover = ui
                .ctx
                .animate_bool(id.with("hover"), response.hovered, Tuning::SNAP);
            let down = press(ui, &response);
            let active = ui.ctx.animate_bool(id.with("sel"), on, Tuning::SNAP);
            let corner = css::active()
                .button_radius
                .map_or(Corner::Capsule, Corner::Radius);
            ui.painter().fill(
                a.shrink(down),
                corner,
                Color::white(0.09 + 0.07 * hover).lerp(text_color(), active),
            );
            center(
                ui,
                a.shrink2(vec2(12_f32.min(width * 0.5), 0.)),
                label,
                SIZE,
                Weight::Semibold,
                text_color().lerp(ink_color(), active),
            );
            if ui.enabled {
                ui.focus_ring(id, a, 12.);
            }
            response.clicked()
        });
        if pressed {
            clicked = Some(identifier.clone());
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_glass::{accessibility::Action, context::Order, input::Event as InputEvent};

    fn options() -> Vec<(String, String)> {
        vec![
            ("indie".into(), "Go deeper into indie".into()),
            ("rnb".into(), "Lean into r&b".into()),
            (
                "long".into(),
                "A very long choice supplied by Spotify that cannot fit on one line".into(),
            ),
        ]
    }

    fn frame(
        ctx: &mut Context,
        width: f32,
        enabled: bool,
        events: &[InputEvent],
    ) -> Option<String> {
        ctx.begin_frame(vec2(width, 320.), 1., ctx.time + 1. / 60., events);
        let layer = ctx.layer(Id::new("weekly-test"), Order::Content);
        let clicked = {
            let mut ui = Ui::new(ctx, layer, Id::new("choices"), rect(0., 0., width, 320.));
            ui.spacing = 0.;
            signal_chips(
                &mut ui,
                "spotify:playlist:weekly",
                &options(),
                &["rnb".into()],
                enabled,
            )
        };
        ctx.end_frame();
        clicked
    }

    #[test]
    fn choices_wrap_and_preserve_full_accessible_labels() {
        let mut ctx = Context::new();
        ctx.set_accessibility(true);
        assert_eq!(frame(&mut ctx, 180., true, &[]), None);
        let nodes = ctx.access_nodes();
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].selected, Some(false));
        assert_eq!(nodes[1].selected, Some(true));
        assert!(nodes[1].rect.top() >= nodes[0].rect.bottom());
        assert!(nodes[2].rect.top() >= nodes[1].rect.bottom());
        for (node, (_, label)) in nodes.iter().zip(options()) {
            assert_eq!(node.label, label);
            assert!(node.focusable && !node.disabled);
            assert!(node.rect.left() >= 0. && node.rect.right() <= 180.);
        }
    }

    #[test]
    fn disabled_choices_ignore_accessibility_and_keyboard_activation() {
        let mut ctx = Context::new();
        ctx.set_accessibility(true);
        frame(&mut ctx, 500., true, &[]);
        let id = ctx.access_nodes()[0].id;
        assert_eq!(
            frame(
                &mut ctx,
                500.,
                true,
                &[InputEvent::Access(id, Action::Click)]
            ),
            Some("indie".into())
        );
        frame(&mut ctx, 500., true, &[InputEvent::Key(Key::Tab)]);
        assert_eq!(
            frame(
                &mut ctx,
                500.,
                false,
                &[
                    InputEvent::Key(Key::Enter),
                    InputEvent::Access(id, Action::Click)
                ]
            ),
            None
        );
        assert!(ctx
            .access_nodes()
            .iter()
            .all(|n| n.disabled && !n.focusable));
    }
}

