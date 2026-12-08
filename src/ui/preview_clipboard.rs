//! Copy from the actual rendered selection, without giving the viewer edit commands.
use super::{editor_menu::plain_text, preview::parser_options};
use eframe::egui::{self, plugin::Plugin, text_selection::LabelSelectionState};
use pulldown_cmark::{Event, Parser, TagEnd};
use std::ops::Range;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct PreviewClipboard {
    document: Option<(u64, u64)>,
    labels: LabelSelectionState,
    has_selection_gesture: bool,
    menu: Option<CopyMenu>,
}

struct CopyMenu {
    at: egui::Pos2,
    text: Option<String>,
}

impl PreviewClipboard {
    pub(super) fn show<R>(
        &mut self,
        ui: &mut egui::Ui,
        document: (u64, u64),
        source: &str,
        draw: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        if self.document != Some(document) {
            *self = Self {
                document: Some(document),
                ..Self::default()
            };
        }
        let ctx = ui.ctx().clone();
        let pane = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let in_preview = |pos| pane.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id());
        let (secondary, opening, primary_start, extending, selecting, escape) = ctx.input(|input| {
            let pointer = &input.pointer;
            let secondary = egui::PointerButton::Secondary;
            let primary = egui::PointerButton::Primary;
            let pos = pointer.interact_pos();
            let pointing_here = pos.is_some_and(|pos| pane.contains(pos));
            let secondary = pointing_here && (pointer.button_pressed(secondary)
                || pointer.button_down(secondary) || pointer.button_clicked(secondary));
            let opening = pointer.button_clicked(egui::PointerButton::Secondary).then_some(pos).flatten();
            let primary_start = pointer.button_pressed(primary);
            let extending = input.modifiers.shift && pointing_here && primary_start;
            let selecting = (pointer.press_origin().is_some_and(|pos| pane.contains(pos))
                && pointer.is_decidedly_dragging() && pointer.button_down(primary))
                || (pointing_here && pointer.button_double_clicked(primary))
                || (self.labels.has_selection() && input.events.iter().any(|event| matches!(event,
                    egui::Event::Key { key, pressed: true, modifiers, .. }
                    if (modifiers.command && *key == egui::Key::A)
                        || (modifiers.shift && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight
                            | egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Home | egui::Key::End))
                )));
            (secondary, opening, primary_start, extending, selecting, input.key_pressed(egui::Key::Escape))
        });
        let opening = opening.filter(|&pos| in_preview(pos));
        if self.menu.is_none() {
            if primary_start && !extending || escape {
                self.has_selection_gesture = false;
            }
            self.has_selection_gesture |= extending || selecting;
        }
        let freeze = (secondary && ctx.pointer_interact_pos().is_some_and(in_preview))
            || self.menu.is_some();
        let saved_selection = freeze.then(|| self.labels.clone());
        // Upstream LabelSelectionState moves a selection on *any* button press.
        // Keep that input out of the read-only renderer while opening its popup.
        // https://github.com/emilk/egui/blob/0.34.1/crates/egui/src/text_selection/label_text_selection.rs
        let pointer = freeze.then(|| ctx.input_mut(|input| std::mem::take(&mut input.pointer)));
        let request = (opening.is_some() && self.has_selection_gesture).then(|| {
            ctx.input_mut(|input| {
                let index = input.events.len();
                input.events.push(egui::Event::Copy);
                index
            })
        });
        let output_mark = request.map(|_| ctx.output(|output| output.commands.len()));

        // Scope label selection (and its copy event) to the viewport being rendered.
        // TextEdit widgets used for read-only code can also answer the same copy event.
        let egui_labels = ctx.plugin::<LabelSelectionState>();
        self.labels.on_begin_pass(ui);
        std::mem::swap(&mut *egui_labels.lock(), &mut self.labels);
        let out = draw(ui);
        std::mem::swap(&mut *egui_labels.lock(), &mut self.labels);
        self.labels.on_end_pass(ui);

        if let Some(index) = request {
            ctx.input_mut(|input| {
                if matches!(input.events.get(index), Some(egui::Event::Copy)) {
                    input.events.remove(index);
                }
            });
        }
        if let Some(pointer) = pointer {
            ctx.input_mut(|input| input.pointer = pointer);
        }
        if let Some(selection) = saved_selection {
            self.labels = selection;
        }
        // The probe never writes to the OS clipboard. Only the chosen menu action does.
        let copied = output_mark.and_then(|mark| {
            ctx.output_mut(|output| {
                let mut copied = None;
                for command in output.commands.split_off(mark) {
                    if let egui::OutputCommand::CopyText(text) = command {
                        if !text.trim().is_empty() {
                            copied = Some(text);
                        }
                    } else {
                        output.commands.push(command);
                    }
                }
                copied
            })
        });
        if let Some(at) = opening {
            self.menu = Some(CopyMenu { at, text: copied });
        }
        if let Some(menu) = &self.menu {
            let mut open = true;
            // Share the editor's menu preset; only anchoring and opening are viewer-specific.
            egui::Popup::context_menu(&ui.response())
                .id(ui.id().with("preview-copy"))
                .at_position(menu.at)
                .open_bool(&mut open)
                .close_behavior(if opening.is_some() {
                    egui::PopupCloseBehavior::IgnoreClicks
                } else {
                    egui::PopupCloseBehavior::CloseOnClickOutside
                })
                .show(|menu_ui| {
                    let (copy, plain) = menu_ui
                        .add_enabled_ui(menu.text.is_some(), |ui| {
                            (
                                ui.button("Copy").clicked(),
                                ui.button("Copy as Plain Text").clicked(),
                            )
                        })
                        .inner;
                    if let Some(text) = menu.text.as_deref()
                        && (copy || plain)
                    {
                        let value = if copy {
                            markdown_selection(source, text).unwrap_or(text)
                        } else {
                            text
                        };
                        menu_ui.copy_text(value.to_owned());
                        menu_ui.close();
                    }
                });
            if !open {
                self.menu = None;
            }
        }
        out
    }
}

struct SourceSpan {
    shown: Range<usize>,
    source: Range<usize>,
    exact: bool,
}

/// Retain source formatting only when the visible selection maps unambiguously.
/// A repeated, unsupported or partial-markup match falls back to the selected text.
fn markdown_selection<'a>(source: &'a str, selection: &str) -> Option<&'a str> {
    // Mapping is a clipboard-only cost. Keep it bounded even for very large notes.
    if source.len() > 1024 * 1024 || selection.trim().is_empty() {
        return None;
    }
    let mut shown = String::new();
    let mut runs = Vec::new();
    let mut containers = Vec::new();
    let mut starts = Vec::new();
    for (event, span) in Parser::new_ext(source, parser_options()).into_offset_iter() {
        match event {
            Event::Start(_) => starts.push((shown.len(), span)),
            Event::End(tag) => {
                let (start, source) = starts.pop()?;
                if start < shown.len() {
                    containers.push(SourceSpan {
                        shown: start..shown.len(),
                        source,
                        exact: false,
                    });
                }
                if matches!(
                    tag,
                    TagEnd::Paragraph
                        | TagEnd::Heading(_)
                        | TagEnd::Item
                        | TagEnd::CodeBlock
                        | TagEnd::TableHead
                        | TagEnd::TableRow
                ) && !shown.ends_with('\n')
                {
                    shown.push_str("\n\n");
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if !text.is_empty() {
                    let start = shown.len();
                    shown.push_str(&text);
                    runs.push(SourceSpan {
                        shown: start..shown.len(),
                        exact: source.get(span.clone()) == Some(text.as_ref()),
                        source: span,
                    });
                }
            }
            Event::SoftBreak => shown.push(' '),
            Event::HardBreak => shown.push('\n'),
            _ => {}
        }
    }
    let needle = selection.trim();
    let start = shown.find(needle)?;
    // Advance by one scalar, so even overlapping occurrences are ambiguous.
    if shown[start + needle.chars().next()?.len_utf8()..].contains(needle) {
        return None;
    }
    let selected = start..start + needle.len();
    let first = runs
        .iter()
        .find(|run| run.shown.contains(&selected.start))?;
    let last = runs
        .iter()
        .find(|run| run.shown.contains(&(selected.end - 1)))?;
    let mut lo = if first.exact {
        first.source.start + selected.start - first.shown.start
    } else if selected.start == first.shown.start {
        first.source.start
    } else {
        return None;
    };
    let mut hi = if last.exact {
        last.source.end - (last.shown.end - selected.end)
    } else if selected.end == last.shown.end {
        last.source.end
    } else {
        return None;
    };
    for span in containers {
        if selected.start <= span.shown.start && span.shown.end <= selected.end {
            lo = lo.min(span.source.start);
            hi = hi.max(span.source.end);
        }
    }
    let candidate = source.get(lo..hi)?.trim_end();
    if Parser::new_ext(candidate, parser_options())
        .any(|event| matches!(event, Event::Html(_) | Event::InlineHtml(_)))
    {
        return None;
    }
    plain_text(candidate)
        .split_whitespace()
        .eq(needle.split_whitespace())
        .then_some(candidate)
}
