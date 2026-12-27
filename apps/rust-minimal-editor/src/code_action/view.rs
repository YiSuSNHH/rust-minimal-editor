//! Hỏi server khi mở, liệt kê gợi ý cạnh con trỏ, Enter để áp dụng.

use eframe::egui::{self, Align2, Label, RichText, Sense, pos2};

use crate::i18n::t;
use crate::language::Shared as Hub;
use crate::shared::Shared;
use crate::theme;
use crate::window::domain::{Input, Motion, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "code_action";

pub struct CodeActions {
    bench: Shared,
    hub: Hub,
    /// `None` khi menu đang đóng.
    selected: Option<usize>,
    /// Lý do không có gợi ý, hiện trong menu thay vì danh sách. Menu vẫn mở tới khi bấm Esc.
    hint: Option<&'static str>,
}

impl CodeActions {
    pub fn new(bench: Shared, hub: Hub) -> Self {
        Self { bench, hub, selected: None, hint: None }
    }

    fn count(&self) -> usize {
        self.hub.borrow().languages.actions().map_or(0, <[_]>::len)
    }

    fn pick(&mut self, at: usize) -> Vec<Request> {
        let id = self.hub.borrow().languages.actions().and_then(|list| list.get(at)).map(|action| action.id);
        if let Some(id) = id {
            self.hub.borrow_mut().languages.choose(id);
        }
        vec![Request::Close(NAME.into())]
    }
}

impl Module for CodeActions {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        (name == "code.action").then(|| {
            self.bench.borrow_mut().other_key();
            if self.selected.is_some() {
                vec![Request::Close(NAME.into())]
            } else {
                vec![Request::Show(NAME.into())]
            }
        })
    }

    fn accepts(&self, command: &str) -> bool {
        command == "code.action"
    }

    fn activated(&mut self) {
        let bench = self.bench.borrow_mut();
        let cursor = bench.editor().document().cursor();
        let path = bench.editor().path().map(std::path::Path::to_path_buf);
        let asked = path.as_deref().is_some_and(|path| {
            self.hub.borrow_mut().languages.ask(&bench.documents(), path, cursor)
        });
        self.selected = Some(0);
        self.hint = None;
        if !asked {
            let known = path.as_deref().and_then(|path| self.hub.borrow().languages.family_of(path)).is_some();
            self.hint = Some(if known { t("code_action.off") } else { t("code_action.unsupported") });
        }
    }

    fn dismissed(&mut self) {
        self.selected = None;
        self.hint = None;
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        let Some(selected) = self.selected else {
            return vec![Request::Close(NAME.into())];
        };
        let count = self.count();
        match input {
            Input::Escape => return vec![Request::Close(NAME.into())],
            Input::Enter if count > 0 => return self.pick(selected.min(count - 1)),
            Input::Move { motion: Motion::Up, .. } => self.selected = Some(selected.saturating_sub(1)),
            Input::Move { motion: Motion::Down, .. } => self.selected = Some((selected + 1).min(count.saturating_sub(1))),
            _ => {}
        }
        Vec::new()
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let Some(selected) = self.selected else {
            return Vec::new();
        };
        let (cursor, titles) = {
            let hub = self.hub.borrow();
            let titles = hub.languages.actions().map(|list| list.iter().map(|a| a.title.clone()).collect::<Vec<_>>());
            (hub.cursor, titles)
        };
        let hint = self.hint;
        let screen = ui.ctx().content_rect();
        let at = cursor.map_or_else(|| screen.center(), |rect| rect.left_bottom());
        let below = at.y + 240.0 < screen.bottom();
        let anchor = if below { at } else { pos2(at.x, cursor.map_or(at.y, |rect| rect.top())) };
        let mut clicked = None;
        egui::Area::new(egui::Id::new(NAME))
            .order(egui::Order::Foreground)
            .pivot(if below { Align2::LEFT_TOP } else { Align2::LEFT_BOTTOM })
            .fixed_pos(anchor)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(520.0);
                    match &titles {
                        _ if hint.is_some() => {
                            ui.add(Label::new(hint.unwrap_or_default()).wrap());
                        }
                        None => {
                            ui.add(Label::new(t("code_action.asking")).selectable(false));
                        }
                        Some(list) if list.is_empty() => {
                            ui.add(Label::new(t("code_action.none")).selectable(false));
                        }
                        Some(list) => {
                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                for (index, title) in list.iter().enumerate() {
                                    let here = index == selected.min(list.len() - 1);
                                    let fill = if here { theme::palette().selected_row } else { theme::palette().background };
                                    let row = egui::Frame::new().fill(fill).show(ui, |ui| {
                                        ui.add(Label::new(RichText::new(title)).selectable(false).sense(Sense::click()).truncate())
                                    });
                                    if row.inner.clicked() {
                                        clicked = Some(index);
                                    }
                                    if here {
                                        row.response.scroll_to_me(None);
                                    }
                                }
                            });
                        }
                    }
                });
            });
        match clicked {
            Some(index) if frame.can_click() => self.pick(index),
            _ => Vec::new(),
        }
    }
}
