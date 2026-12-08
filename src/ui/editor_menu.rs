//! Clipboard and Markdown source edits for the shared editor context menu.
use super::{edit::RecordingBuffer, preview::parser_options};
use eframe::egui::{
    self, TextBuffer,
    text::{CCursor, CCursorRange},
    text_edit::{TextEditOutput, TextEditState},
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[cfg(test)]
#[path = "editor_menu_tests.rs"]
mod tests;

#[derive(Clone, Copy)]
enum Action {
    CopyMarkdown,
    CopyPlainText,
    Format(Format),
}

#[derive(Clone, Copy)]
enum Format {
    Inline(Inline),
    Heading(u8),
}

#[derive(Clone, Copy)]
enum Inline {
    Bold,
    Italic,
    Strikethrough,
    Code,
}

struct Edit {
    chars: Range<usize>,
    replacement: String,
}

pub(super) fn selection_before_secondary_press(
    ui: &egui::Ui,
    id: egui::Id,
) -> Option<CCursorRange> {
    // egui 0.34 TextEdit moves its cursor on any mouse-button press, before
    // the secondary click can open a menu on release. Preserve the highlight.
    let secondary_only = ui.input(|i| {
        let pointer = &i.pointer;
        (pointer.button_pressed(egui::PointerButton::Secondary)
            || pointer.button_down(egui::PointerButton::Secondary))
            && !pointer.button_pressed(egui::PointerButton::Primary)
            && !pointer.button_down(egui::PointerButton::Primary)
    });
    if !secondary_only || !ui.memory(|m| m.has_focus(id)) {
        return None;
    }
    egui::TextEdit::load_state(ui.ctx(), id)?
        .cursor
        .char_range()
        .filter(|range| !range.is_empty())
}

pub(super) fn restore_selection(output: &mut TextEditOutput, selection: Option<CCursorRange>) {
    if let Some(selection) = selection
        && !output.response.changed()
        && output.state.cursor.char_range() != Some(selection)
    {
        store_cursor(&mut output.state, &output.response, selection);
        output
            .response
            .ctx
            .request_discard("restore selection for editor context menu");
    }
}

fn store_cursor(state: &mut TextEditState, response: &egui::Response, cursor: CCursorRange) {
    state.cursor.set_char_range(Some(cursor));
    state.clone().store(&response.ctx, response.id);
}

pub(super) fn show(output: &mut TextEditOutput, buffer: &mut RecordingBuffer<'_>) {
    let response = &output.response;
    let ctx = &response.ctx;
    let opening = response.secondary_clicked();
    if !opening && !response.context_menu_opened() {
        return;
    }

    // Use the stored selection, even if a popup click took focus away from TextEdit.
    let mut cursor = output
        .state
        .cursor
        .range(&output.galley)
        .unwrap_or_default();
    if opening {
        if cursor.as_sorted_char_range().is_empty()
            && let Some(pos) = response.interact_pointer_pos()
        {
            cursor = CCursorRange::one(output.galley.cursor_from_pos(pos - output.galley_pos));
            store_cursor(&mut output.state, response, cursor);
        }
        response.request_focus();
    }

    let chars = cursor.as_sorted_char_range();
    let has_selection = !chars.is_empty();
    let mut action = None;
    egui::Popup::context_menu(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.add_enabled_ui(has_selection, |ui| {
                menu_item(ui, "Copy", Action::CopyMarkdown, &mut action);
                menu_item(ui, "Copy as Plain Text", Action::CopyPlainText, &mut action);
            });
            ui.separator();
            ui.add_enabled_ui(has_selection, |ui| {
                for (label, style) in [
                    ("Bold", Inline::Bold),
                    ("Italic", Inline::Italic),
                    ("Strikethrough", Inline::Strikethrough),
                    ("Inline Code", Inline::Code),
                ] {
                    menu_item(
                        ui,
                        label,
                        Action::Format(Format::Inline(style)),
                        &mut action,
                    );
                }
            });
            menu_item(
                ui,
                "Heading 1",
                Action::Format(Format::Heading(1)),
                &mut action,
            );
            ui.menu_button("Heading", |ui| {
                for level in 1..=6 {
                    menu_item(
                        ui,
                        format!("Heading {level}"),
                        Action::Format(Format::Heading(level)),
                        &mut action,
                    );
                }
            });
        });

    let Some(action) = action else {
        return;
    };
    egui::Popup::close_id(ctx, egui::Popup::default_response_id(response));
    response.request_focus();
    match action {
        Action::CopyMarkdown | Action::CopyPlainText => {
            let selected = &buffer.as_str()[byte_range(buffer, &chars)];
            ctx.copy_text(match action {
                Action::CopyPlainText => plain_text(selected),
                _ => selected.to_owned(),
            });
        }
        Action::Format(format) => {
            if let Some(edit) = format.edit(buffer, chars.clone()) {
                // Use the widget's history so one menu command is one undo step.
                // https://docs.rs/egui/0.34.1/egui/text_edit/struct.TextEditState.html
                let mut undoer = output.state.undoer();
                undoer.add_undo(&(cursor, buffer.as_str().to_owned()));

                let start = edit.chars.start;
                let trailing = edit.chars.end.saturating_sub(chars.start);
                let end = start + buffer.replace_char_range(edit.chars, &edit.replacement);
                let new_cursor = if !has_selection {
                    CCursorRange::one(CCursor::new(end.saturating_sub(trailing).max(start)))
                } else if cursor.is_sorted() {
                    CCursorRange::two(CCursor::new(start), CCursor::new(end))
                } else {
                    CCursorRange::two(CCursor::new(end), CCursor::new(start))
                };

                let after = (new_cursor, buffer.as_str().to_owned());
                // Like typing, an edit made after Undo must invalidate Redo.
                undoer.feed_state(ctx.input(|i| i.time), &after);
                undoer.add_undo(&after);
                output.state.set_undoer(undoer);
                store_cursor(&mut output.state, response, new_cursor);
            }
        }
    }
}

fn menu_item(
    ui: &mut egui::Ui,
    label: impl Into<egui::WidgetText>,
    action: Action,
    choice: &mut Option<Action>,
) {
    if ui.button(label).clicked() {
        *choice = Some(action);
        ui.close();
    }
}

fn byte_range(buffer: &dyn TextBuffer, chars: &Range<usize>) -> Range<usize> {
    buffer.byte_index_from_char_index(chars.start)..buffer.byte_index_from_char_index(chars.end)
}

impl Format {
    fn edit(self, buffer: &dyn TextBuffer, mut chars: Range<usize>) -> Option<Edit> {
        let source = buffer.as_str();
        let mut bytes = byte_range(buffer, &chars);
        let replacement = match self {
            Self::Inline(style) => {
                if source[bytes.clone()].trim().is_empty() {
                    return None;
                }
                // A UTF-8 BOM belongs to the file, outside any inserted markup.
                if bytes.start == 0 && source.starts_with('\u{feff}') {
                    bytes.start += '\u{feff}'.len_utf8();
                    chars.start += 1;
                }
                let mut out = String::new();
                for line in source[bytes.clone()].split_inclusive('\n') {
                    style.append_formatted(line, &mut out);
                }
                out
            }
            Self::Heading(level) => {
                let caret_only = chars.is_empty();
                if !caret_only && source[bytes.clone()].trim().is_empty() {
                    return None;
                }

                let line_start = source[..bytes.start].rfind('\n').map_or(0, |i| i + 1);
                let before = &source[line_start..bytes.start];
                if caret_only || is_heading_prefix(before, line_start == 0) {
                    chars.start -= before.chars().count();
                    bytes.start = line_start;
                }
                if caret_only {
                    let end = source[bytes.end..]
                        .find('\n')
                        .map_or(source.len(), |i| bytes.end + i);
                    chars.end += source[bytes.end..end].chars().count();
                    bytes.end = end;
                }

                let selected = &source[bytes.clone()];
                let starts_line = bytes.start == line_start;
                let mut out = headings(selected, level, caret_only, bytes.start == 0, starts_line);
                // ATX headings must start a line. Separate partial selections without
                // rewriting the unselected prose or changing the note's line endings.
                if !starts_line && !selected.starts_with(['\n', '\r']) {
                    out.insert_str(0, line_ending_at(source, bytes.start));
                }
                let after = source[bytes.end..].split('\n').next().unwrap_or_default();
                if !selected.ends_with('\n') && !after.trim().is_empty() {
                    out.push_str(line_ending_at(source, bytes.end));
                }
                out
            }
        };
        (source[bytes] != replacement).then_some(Edit { chars, replacement })
    }
}

impl Inline {
    fn append_formatted(self, line: &str, out: &mut String) {
        let body = line.trim();
        if body.is_empty() {
            out.push_str(line);
            return;
        }
        // Whitespace immediately inside emphasis markers prevents Markdown parsing.
        let start = line.len() - line.trim_start().len();
        out.push_str(&line[..start]);
        if let Some(unwrapped) = self.unwrapped(body) {
            out.push_str(&unwrapped);
        } else {
            match self {
                Self::Bold => out.push_str(&format!("**{body}**")),
                Self::Italic => out.push_str(&format!("*{body}*")),
                Self::Strikethrough => out.push_str(&format!("~~{body}~~")),
                Self::Code => {
                    let max_run = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                    let fence = "`".repeat(max_run + 1);
                    let pad = if body.starts_with('`') || body.ends_with('`') {
                        " "
                    } else {
                        ""
                    };
                    out.push_str(&format!("{fence}{pad}{body}{pad}{fence}"));
                }
            }
        }
        out.push_str(&line[start + body.len()..]);
    }

    fn unwrapped(self, body: &str) -> Option<pulldown_cmark::CowStr<'_>> {
        let first = *body.as_bytes().first()?;
        let width = match self {
            Self::Bold if matches!(first, b'*' | b'_') => 2,
            Self::Italic if matches!(first, b'*' | b'_') => 1,
            Self::Strikethrough if body.starts_with("~~") => 2,
            Self::Code if first == b'`' => 0,
            _ => return None,
        };
        // Only remove a pair the Markdown parser recognizes as this exact style.
        // For example, an Italic action must not strip one '*' from '**bold**'.
        Parser::new_ext(body, Options::ENABLE_STRIKETHROUGH)
            .into_offset_iter()
            .find_map(|(event, span)| {
                if span != (0..body.len()) {
                    return None;
                }
                match (self, event) {
                    (Self::Bold, Event::Start(Tag::Strong))
                    | (Self::Italic, Event::Start(Tag::Emphasis))
                    | (Self::Strikethrough, Event::Start(Tag::Strikethrough)) => {
                        Some(body[width..body.len() - width].into())
                    }
                    (Self::Code, Event::Code(text)) => Some(text),
                    _ => None,
                }
            })
    }
}

fn line_ending_at(source: &str, offset: usize) -> &'static str {
    let newline = source[offset..]
        .find('\n')
        .map(|i| offset + i)
        .or_else(|| source[..offset].rfind('\n'));
    if newline.is_some_and(|i| source[..i].ends_with('\r')) {
        "\r\n"
    } else {
        "\n"
    }
}

fn is_heading_prefix(before: &str, file_start: bool) -> bool {
    let before = if file_start {
        before.strip_prefix('\u{feff}').unwrap_or(before)
    } else {
        before
    };
    if before.trim_matches([' ', '\t']).is_empty() {
        return true;
    }
    let body = before.trim_start_matches(' ');
    before.len() - body.len() <= 3
        && heading_marker_len(body).is_some_and(|n| {
            // Include the existing marker when only the heading text was highlighted.
            !body[n..].is_empty() && body[n..].trim_matches([' ', '\t']).is_empty()
        })
}

fn heading_marker_len(body: &str) -> Option<usize> {
    let hashes = body.bytes().take_while(|&b| b == b'#').count();
    let rest = &body[hashes..];
    ((1..=6).contains(&hashes) && (rest.is_empty() || rest.starts_with([' ', '\t'])))
        .then_some(hashes)
}

fn headings(
    lines: &str,
    level: u8,
    caret_only: bool,
    file_start: bool,
    starts_line: bool,
) -> String {
    let prefix = "#".repeat(usize::from(level));
    let mut out = String::new();
    for (i, line) in lines.split('\n').enumerate() {
        if i != 0 {
            out.push('\n');
        }
        let (line, ending) = line
            .strip_suffix('\r')
            .map_or((line, ""), |body| (body, "\r"));
        let line = if file_start && i == 0 {
            line.strip_prefix('\u{feff}').map_or(line, |body| {
                out.push('\u{feff}');
                body
            })
        } else {
            line
        };
        if caret_only || !line.trim().is_empty() {
            let unindented = line.trim_start_matches(' ');
            let spaces = line.len() - unindented.len();
            let indent = if spaces <= 3 && !unindented.starts_with('\t') {
                spaces
            } else {
                0
            };
            out.push_str(&line[..indent]);
            let body = &line[indent..];
            out.push_str(&prefix);
            if (i > 0 || starts_line)
                && let Some(hashes) = heading_marker_len(body)
            {
                let rest = &body[hashes..];
                if rest.is_empty() {
                    out.push(' ');
                }
                out.push_str(rest);
            } else {
                out.push(' ');
                out.push_str(body);
            }
        } else {
            out.push_str(line);
        }
        out.push_str(ending);
    }
    out
}

fn plain_text(markdown: &str) -> String {
    let mut out = String::new();
    for event in Parser::new_ext(markdown, parser_options()) {
        match event {
            Event::Text(text)
            | Event::Code(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text) => out.push_str(&text),
            Event::SoftBreak | Event::HardBreak => out.push('\n'),
            Event::TaskListMarker(checked) => out.push_str(if checked { "☑ " } else { "☐ " }),
            Event::End(TagEnd::TableCell) => out.push('\t'),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if out.ends_with('\t') {
                    out.pop();
                }
                out.push('\n');
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition,
            ) => {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
    if out.ends_with('\n') {
        out.pop();
    }
    out
}
