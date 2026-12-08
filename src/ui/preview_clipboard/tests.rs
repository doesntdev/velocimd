use super::*;
use crate::ui::{VelocimdApp, preview_sync_tests::test_app};

#[test]
fn viewer_copy_keeps_a_unique_inline_markdown_span() {
    assert_eq!(
        markdown_selection("A **café** with tea.", "café"),
        Some("**café**")
    );
    assert_eq!(
        markdown_selection("A **café** with tea.", "café with"),
        Some("**café** with")
    );
    assert_eq!(markdown_selection("# Café\n\nNext", "Café"), Some("# Café"));
}

#[test]
fn viewer_copy_does_not_guess_between_visually_identical_spans() {
    assert_eq!(markdown_selection("**café** and *café*", "café"), None);
    assert_eq!(
        markdown_selection("A <!-- hidden --> **note**", "A  note"),
        None
    );
}

struct Viewer {
    _temp: tempfile::TempDir,
    app: VelocimdApp,
    ctx: egui::Context,
}

impl Viewer {
    fn new(source: &str) -> Self {
        let (_temp, app) = test_app(source);
        Self {
            _temp,
            app,
            ctx: egui::Context::default(),
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(720.0, 540.0),
                )),
                events,
                ..Default::default()
            },
            |ui| self.app.preview_pane(ui, false),
        )
    }

    fn press(&mut self, at: egui::Pos2, mouse: egui::PointerButton) -> egui::FullOutput {
        self.frame(vec![egui::Event::PointerMoved(at), button(at, mouse, true)])
    }
}

fn button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn text<'a>(output: &'a egui::FullOutput, label: &str) -> Option<&'a egui::epaint::TextShape> {
    fn painted<'a>(shape: &'a egui::Shape, label: &str) -> Option<&'a egui::epaint::TextShape> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| painted(shape, label)),
            _ => None,
        }
    }
    output
        .shapes
        .iter()
        .find_map(|shape| painted(&shape.shape, label))
}

#[test]
fn viewer_context_menu_copies_a_highlight_without_mutating_the_note() {
    for (label, expected) in [("Copy", "**café**"), ("Copy as Plain Text", "café")] {
        let mut viewer = Viewer::new("**café**");
        viewer.frame(vec![]);
        let output = viewer.frame(vec![]);
        let text_shape = text(&output, "café").expect("rendered emphasis");
        let galley = &text_shape.galley;
        let start = text_shape.pos + galley.pos_from_cursor(galley.begin()).center().to_vec2();
        // Stay just inside the last glyph's hit area, but on its ending side.
        let end = text_shape.pos + galley.pos_from_cursor(galley.end()).center().to_vec2()
            - egui::vec2(1.0, 0.0);
        let primary = egui::PointerButton::Primary;
        let secondary = egui::PointerButton::Secondary;
        viewer.press(start + egui::vec2(1.0, 0.0), primary);
        viewer.frame(vec![egui::Event::PointerMoved(end)]);
        viewer.frame(vec![button(end, primary, false)]);
        let at = start.lerp(end, 0.5);
        viewer.press(at, secondary);
        let opening = viewer.frame(vec![button(at, secondary, false)]);
        assert!(
            opening
                .platform_output
                .commands
                .iter()
                .all(|cmd| !matches!(cmd, egui::OutputCommand::CopyText(_)))
        );
        let menu = viewer.frame(vec![]);
        assert!(text(&menu, "Copy").is_some());
        assert!(text(&menu, "Copy as Plain Text").is_some());
        assert!(text(&menu, "Bold").is_none() && text(&menu, "Heading").is_none());
        let item = text(&menu, label).expect("clipboard menu action");
        let item_pos = item.pos + item.galley.rect.center().to_vec2();
        viewer.press(item_pos, primary);
        let output = viewer.frame(vec![button(item_pos, primary, false)]);
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(text) if text == expected))
        );
        assert_eq!(
            viewer.app.state.active_document().unwrap().content,
            "**café**"
        );
        assert!(viewer.app.autosave_due.is_none());
    }
}
