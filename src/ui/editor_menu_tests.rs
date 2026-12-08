use super::*;
use crate::ui::{EditorOutcome, VelocimdApp, preview_sync_tests::test_app};

fn formatted(source: &str, selection: Range<usize>, format: Format) -> String {
    let mut text = source.to_owned();
    let Some(edit) = format.edit(&text, selection) else {
        return text;
    };
    text.delete_char_range(edit.chars.clone());
    text.insert_text(&edit.replacement, edit.chars.start);
    text
}

#[test]
fn inline_format_keeps_unicode_whitespace_and_line_endings() {
    assert_eq!(
        formatted("é   猫\r\nλ!", 2..8, Format::Inline(Inline::Bold)),
        "é   **猫**\r\n**λ**!"
    );
    assert_eq!(
        formatted("**café**", 0..8, Format::Inline(Inline::Italic)),
        "***café***"
    );
    assert_eq!(
        formatted("~~done~~", 0..8, Format::Inline(Inline::Strikethrough)),
        "done"
    );
}

#[test]
fn inline_code_uses_a_longer_fence_for_selected_backticks() {
    assert_eq!(
        formatted("`literal", 0..8, Format::Inline(Inline::Code)),
        "`` `literal ``"
    );
    assert_eq!(
        formatted("`` `literal ``", 0..14, Format::Inline(Inline::Code)),
        "`literal"
    );
}

#[test]
fn heading_replaces_the_existing_level_without_touching_unselected_lines() {
    assert_eq!(
        formatted("\u{feff}## 猫\r\n\r\nline\nnext", 4..13, Format::Heading(6)),
        "\u{feff}###### 猫\r\n\r\n###### line\nnext"
    );
    assert_eq!(formatted("last\n", 5..5, Format::Heading(2)), "last\n## ");
}

#[test]
fn all_heading_levels_produce_their_markdown_prefix() {
    for (level, expected) in (1..=6).zip([
        "# Title",
        "## Title",
        "### Title",
        "#### Title",
        "##### Title",
        "###### Title",
    ]) {
        assert_eq!(formatted("Title", 2..2, Format::Heading(level)), expected);
    }
}

#[test]
fn heading_selection_splits_a_line_without_formatting_its_neighbors() {
    let before = "First\r\nbefore ";
    let selection = "猫";
    let start = before.chars().count();
    let source = format!("{before}{selection} after\r\nLast");
    let result = formatted(&source, start..start + 1, Format::Heading(1));
    assert_eq!(result, "First\r\nbefore \r\n# 猫\r\n after\r\nLast");
    assert!(crate::markdown::render_to_html(&result).contains("<h1>猫</h1>"));
}

#[test]
fn plain_text_copy_keeps_visible_labels_without_markdown_syntax() {
    assert_eq!(
        plain_text("### Notes\n\n**café** and [a link](https://example.test), `x`"),
        "Notes\ncafé and a link, x"
    );
}

struct Editor {
    _temp: tempfile::TempDir,
    app: VelocimdApp,
    ctx: egui::Context,
    outcome: EditorOutcome,
}

impl Editor {
    fn new(source: &str) -> Self {
        let (_temp, app) = test_app(source);
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        Self {
            _temp,
            app,
            ctx,
            outcome: EditorOutcome::default(),
        }
    }

    fn render(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(750.0, 540.0),
                )),
                events,
                ..Default::default()
            },
            |ui| self.outcome = self.app.editor_pane(ui, &self.ctx, false),
        )
    }

    fn click(&mut self, pos: egui::Pos2, button: egui::PointerButton) -> egui::FullOutput {
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.render(vec![egui::Event::PointerMoved(pos), event(true)]);
        self.render(vec![event(false)])
    }

    fn command_key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            self.render(vec![egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            }]);
        }
    }

    fn select_document(&mut self) -> egui::Pos2 {
        self.render(vec![]);
        let pos = self.outcome.visible_response_rect.unwrap().min + egui::vec2(90.0, 25.0);
        self.click(pos, egui::PointerButton::Primary);
        self.command_key(egui::Key::A);
        pos
    }

    fn drag_select(&mut self, source: &str, range: Range<usize>) -> egui::Pos2 {
        let output = self.render(vec![]);
        let text = output
            .shapes
            .iter()
            .find_map(|shape| text_shape(&shape.shape, source))
            .expect("editor should render the fixture");
        let pos = |index| {
            text.pos
                + text
                    .galley
                    .pos_from_cursor(CCursor::new(index))
                    .center()
                    .to_vec2()
        };
        let start = pos(range.start);
        let end = pos(range.end);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        self.render(vec![egui::Event::PointerMoved(start), button(start, true)]);
        self.render(vec![egui::Event::PointerMoved(end)]);
        self.render(vec![button(end, false)]);
        start.lerp(end, 0.5)
    }

    fn choose_menu_item(&mut self, pos: egui::Pos2, label: &str) -> egui::FullOutput {
        self.click(pos, egui::PointerButton::Secondary);
        let item = self.menu_item_position(label);
        self.click(item, egui::PointerButton::Primary)
    }

    fn menu_item_position(&mut self, label: &str) -> egui::Pos2 {
        let output = self.render(vec![]);
        output
            .shapes
            .iter()
            .find_map(|shape| text_center(&shape.shape, label))
            .unwrap_or_else(|| panic!("right-click menu should render {label}"))
    }

    fn content(&self) -> &str {
        &self.app.state.active_document().unwrap().content
    }
}

fn text_center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
    let text = text_shape(shape, label)?;
    Some(text.pos + text.galley.rect.center().to_vec2())
}

fn text_shape<'a>(shape: &'a egui::Shape, label: &str) -> Option<&'a egui::epaint::TextShape> {
    match shape {
        egui::Shape::Text(text) if text.galley.text() == label => Some(text),
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_shape(shape, label)),
        _ => None,
    }
}

#[test]
fn right_click_copy_uses_the_highlight_without_editing_the_document() {
    let mut editor = Editor::new("**café**");
    let pos = editor.select_document();
    for (label, expected) in [("Copy", "**café**"), ("Copy as Plain Text", "café")] {
        let output = editor.choose_menu_item(pos, label);
        assert!(output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if text == expected)
        }));
        // Publish the closed popup frame before clicking again. egui hit-tests
        // against the previous pass, which still holds the popup on release.
        let closed = editor.render(vec![]);
        assert!(closed.shapes.iter().all(|shape| {
            text_shape(&shape.shape, "Copy").is_none()
                && text_shape(&shape.shape, "Copy as Plain Text").is_none()
        }));
    }
    assert_eq!(editor.content(), "**café**");
    assert!(editor.app.autosave_due.is_none());
}

#[test]
fn right_click_bold_edits_the_highlight_and_undo_restores_the_source() {
    let mut editor = Editor::new("café 🦀");
    let pos = editor.select_document();
    editor.choose_menu_item(pos, "Bold");
    assert_eq!(editor.content(), "**café 🦀**");
    assert!(editor.app.autosave_due.is_some());
    editor.command_key(egui::Key::Z);
    assert_eq!(editor.content(), "café 🦀");
    editor.command_key(egui::Key::Y);
    assert_eq!(editor.content(), "**café 🦀**");
}

#[test]
fn right_click_heading_one_formats_only_the_dragged_selection() {
    let source = "Before café after";
    let mut editor = Editor::new(source);
    let pos = editor.drag_select(source, 7..11);
    editor.click(pos, egui::PointerButton::Secondary);
    let menu = editor.render(vec![]);
    assert!(
        menu.shapes
            .iter()
            .all(|shape| text_shape(&shape.shape, "Heading 1").is_none())
    );
    let heading = editor.menu_item_position("Heading");
    editor.render(vec![egui::Event::PointerMoved(heading)]);
    let level = editor.menu_item_position("Heading 1");
    editor.click(level, egui::PointerButton::Primary);
    assert_eq!(editor.content(), "Before \n# café\n after");
    editor.command_key(egui::Key::Z);
    assert_eq!(editor.content(), source);
}

#[test]
fn heading_submenu_formats_the_right_clicked_line_without_a_selection() {
    let mut editor = Editor::new("First\nSecond");
    editor.render(vec![]);
    let row = &editor.outcome.galley.as_ref().unwrap().rows[1];
    let pos = egui::pos2(
        editor.outcome.visible_response_rect.unwrap().left() + 55.0,
        editor.outcome.galley_top + row.pos.y + row.size.y / 2.0,
    );
    editor.click(pos, egui::PointerButton::Secondary);
    let heading = editor.menu_item_position("Heading");
    editor.render(vec![egui::Event::PointerMoved(heading)]);
    let level = editor.menu_item_position("Heading 4");
    editor.click(level, egui::PointerButton::Primary);
    assert_eq!(editor.content(), "First\n#### Second");
}
