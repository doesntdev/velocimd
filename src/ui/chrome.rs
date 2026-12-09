//! Shared tab chrome. Targets supply labels, menu contents and effects; the
//! button/menu/close/add painter and its spacing remain the native implementation.
use super::*;
use egui::containers::menu::MenuButton;

struct ChromeTab {
    index: usize,
    title: String,
    hover: String,
    active: bool,
    width: f32,
    #[cfg(not(target_arch = "wasm32"))]
    path: PathBuf,
}

impl VelocimdApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn document_folder(&self) -> Option<&Path> {
        self.state.active_document()?.path.as_deref()?.parent()
    }

    fn chrome_tabs(&self) -> Vec<ChromeTab> {
        #[cfg(not(target_arch = "wasm32"))]
        return self
            .state
            .folder_tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| ChromeTab {
                index,
                title: folder_title(&tab.path),
                hover: tab.path.display().to_string(),
                active: self
                    .document_folder()
                    .map_or(index == self.state.active_folder_tab, |folder| {
                        tab.path.as_path() == folder
                    }),
                path: tab.path.clone(),
                width: 0.0,
            })
            .collect();
        #[cfg(target_arch = "wasm32")]
        self.state
            .documents
            .iter()
            .enumerate()
            .map(|(index, document)| ChromeTab {
                index,
                title: document.title.clone(),
                hover: "Browser document · local draft, not a mounted folder".into(),
                active: index == self.state.active_document,
                width: 0.0,
            })
            .collect()
    }

    pub(super) fn folder_tabs(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tokens = self.tokens();
        let mut tabs = self.chrome_tabs();
        // Closing a navigation tab does not close the document. Its actual
        // folder stays visible until another document becomes active.
        #[cfg(not(target_arch = "wasm32"))]
        let document_folder = self
            .document_folder()
            .filter(|_| !tabs.iter().any(|tab| tab.active))
            .map(|folder| (folder_title(folder), folder.display().to_string()));
        #[cfg(target_arch = "wasm32")]
        let document_folder: Option<(String, String)> = None;
        let can_close = tabs.len() > 1;
        let close_width = if can_close { 24.0 } else { 0.0 };
        let mut close_requested = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut selected_file = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut selected_folder = None;
        let spacing = ui.spacing().item_spacing.x;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let padding = ui.spacing().button_padding.x * 2.0;
        let label_width = |ui: &mut egui::Ui, title: &str| {
            ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(title.to_owned(), font.clone(), tokens.text)
                    .size()
                    .x
            })
        };
        let document_folder_width = document_folder.as_ref().map_or(0.0, |(title, _)| {
            (label_width(ui, title) + padding).max(132.0) + spacing
        });
        let needed_width = 30.0
            + spacing
            + document_folder_width
            + tabs
                .iter_mut()
                .map(|tab| {
                    tab.width = (label_width(ui, &tab.title) + padding + close_width).max(132.0);
                    tab.width + spacing
                })
                .sum::<f32>();
        let scroll_tabs = needed_width > ui.available_width();
        let active_tab = tabs
            .iter()
            .find(|tab| tab.active)
            .map(|tab| egui::Id::new((tab.index, &tab.hover)))
            .or_else(|| {
                document_folder
                    .as_ref()
                    .map(|(_, path)| egui::Id::new(path))
            });
        let reveal_id = ui.make_persistent_id("active_tab_reveal");
        let reveal_state = (scroll_tabs, active_tab);
        let reveal_active = ctx.data_mut(|data| {
            let before = data.get_temp::<(bool, Option<egui::Id>)>(reveal_id);
            data.insert_temp(reveal_id, reveal_state);
            scroll_tabs && before != Some(reveal_state)
        });
        let paint_tabs = |ui: &mut egui::Ui| {
            ui.horizontal_centered(|ui| {
                for tab in tabs {
                    let (fill, border, color) = if tab.active {
                        (tokens.panel_bg_active, tokens.border_active, tokens.text)
                    } else {
                        (tokens.panel_bg, tokens.border, tokens.text_muted)
                    };
                    let width = tab.width;
                    let frame = egui::Frame::new()
                        .fill(fill)
                        .corner_radius(6)
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, HEADER_CONTROL_HEIGHT),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    let button = egui::Button::new(
                                        egui::RichText::new(&tab.title).color(color),
                                    )
                                    .frame_when_inactive(false)
                                    .wrap_mode(egui::TextWrapMode::Extend)
                                    .min_size(egui::vec2(
                                        width - close_width,
                                        HEADER_CONTROL_HEIGHT,
                                    ));
                                    let menu = MenuButton::from_button(button);
                                    let (response, _) = menu.ui(ui, |ui| {
                                        #[cfg(not(target_arch = "wasm32"))]
                                        folder_tab_menu(
                                            ui,
                                            &mut self.folder_entry_cache,
                                            &tab.path,
                                            &mut selected_file,
                                            &mut selected_folder,
                                        );
                                        #[cfg(target_arch = "wasm32")]
                                        {
                                            ui.label(&tab.title);
                                            ui.small("Browser document · local draft only");
                                            ui.small("Open imports a copy; Save downloads a copy.");
                                        }
                                    });
                                    self.ui_probe.control(
                                        format!("tab:{}", tab.index),
                                        &response,
                                        tab.active,
                                    );
                                    if response.clicked() {
                                        #[cfg(not(target_arch = "wasm32"))]
                                        {
                                            self.state.active_folder_tab = tab.index;
                                            self.persist_state();
                                        }
                                        #[cfg(target_arch = "wasm32")]
                                        {
                                            let _ = self.browser_action("select", tab.index);
                                        }
                                    }
                                    response.on_hover_text(&tab.hover);
                                    if can_close {
                                        let close = compact_icon_button(
                                            ui,
                                            Icon::X,
                                            format!(
                                                "Close {} tab {}",
                                                if cfg!(target_arch = "wasm32") {
                                                    "document"
                                                } else {
                                                    "folder"
                                                },
                                                tab.hover
                                            ),
                                        );
                                        self.ui_probe.control(
                                            format!("tab-close:{}", tab.index),
                                            &close,
                                            false,
                                        );
                                        if close.clicked() {
                                            close_requested = Some(tab.index);
                                        }
                                        ui.add_space(4.0);
                                    }
                                },
                            );
                        });
                    ui.painter().rect_stroke(
                        frame.response.rect,
                        6,
                        egui::Stroke::new(1.0, border),
                        egui::StrokeKind::Inside,
                    );
                    if self.ui_probe.enabled() {
                        self.ui_probe
                            .region(format!("tab_frame:{}", tab.index), frame.response.rect);
                    }
                    if reveal_active && tab.active {
                        frame
                            .response
                            .scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                    }
                }
                if let Some((title, path)) = document_folder {
                    let size = egui::vec2(document_folder_width - spacing, HEADER_CONTROL_HEIGHT);
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                    if reveal_active {
                        response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                    }
                    response.on_hover_text(path);
                    let painter = ui.painter();
                    painter.rect_filled(rect, 6, tokens.panel_bg_active);
                    painter.rect_stroke(
                        rect,
                        6,
                        egui::Stroke::new(1.0, tokens.border_active),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        title,
                        font.clone(),
                        tokens.text,
                    );
                    self.ui_probe.region("document_folder", rect);
                }
                let add = icon_button(
                    ui,
                    Icon::Plus,
                    false,
                    if cfg!(target_arch = "wasm32") {
                        "New browser document".to_string()
                    } else {
                        "New folder tab".to_string()
                    },
                );
                self.ui_probe.control("tab-add", &add, false);
                if add.clicked() {
                    #[cfg(not(target_arch = "wasm32"))]
                    self.select_folder_tab(ctx);
                    #[cfg(target_arch = "wasm32")]
                    self.run_command(ctx, Command::NewTab);
                }
            });
        };
        if scroll_tabs {
            // Bound the navigation allocation, not its content: every tab/close/add
            // control stays reachable by horizontal wheel or touch scrolling.
            let output = egui::ScrollArea::horizontal()
                .id_salt("navigation_tabs")
                .max_width(ui.available_width().max(0.0))
                .max_height(HEADER_CONTROL_HEIGHT)
                .min_scrolled_width(0.0)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, paint_tabs);
            self.ui_probe.region("tabs_viewport", output.inner_rect);
        } else {
            paint_tabs(ui);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = selected_folder {
                if self.state.add_folder_tab(path.clone()) {
                    self.status_message = Some(format!("Folder tab {}", short_path(&path)));
                    self.persist_state();
                } else {
                    self.status_message = Some("Could not open folder tab".to_string());
                }
            }
            if let Some(path) = selected_file {
                self.open_markdown_file(ctx, path);
            }
            if let Some(index) = close_requested {
                self.state.close_folder_tab_at(index);
                self.persist_state();
            }
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(index) = close_requested {
            // Confirmation runs outside the render borrow; completion is
            // generation-bound so it cannot close a newer selected draft.
            self.request_browser_close(index);
        }
    }
}
