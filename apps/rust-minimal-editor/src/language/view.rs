//! Mục trạng thái của ngôn ngữ trong tab đang chọn. Bấm để tin thư mục và bật server, hoặc thu hồi.

use eframe::egui::{self, Align2, Button, Label, RichText, Sense, vec2};
use editor::{Family, Task};

use super::Shared as Hub;
use crate::i18n::{t, tf};
use crate::shared::Shared;
use crate::window::domain::Request;
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "language_status";

fn label(family: Family) -> &'static str {
    match family {
        Family::Rust => "Rust",
        Family::TypeScript => "TS/JS",
        Family::Php => "PHP",
    }
}

/// Chữ trên thanh trạng thái khi server không chạy: đã hỏng, hoặc thư mục chưa được bật.
pub fn status_text(hub: &super::Hub, root: &std::path::Path, family: Family) -> String {
    let failed = hub.trusts(root) && hub.has_failed(family);
    if failed { tf("language.failed", &[label(family)]) } else { tf("language.off", &[label(family)]) }
}

/// Chữ của một việc nền: tiêu đề, thông báo, phần trăm, và số việc khác còn lại.
fn progress_text(task: &Task, more: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !task.title.is_empty() {
        parts.push(task.title.clone());
    }
    if let Some(message) = &task.message {
        parts.push(message.clone());
    }
    if let Some(percent) = task.percent {
        parts.push(format!("{percent}%"));
    }
    if more > 0 {
        parts.push(format!("+{more}"));
    }
    if parts.is_empty() { "…".into() } else { parts.join(" ") }
}

pub struct LanguageStatus {
    bench: Shared,
    hub: Hub,
    asking: bool,
}

impl LanguageStatus {
    pub fn new(bench: Shared, hub: Hub) -> Self {
        Self { bench, hub, asking: false }
    }
}

impl Module for LanguageStatus {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let (family, errors, root, busy) = {
            let bench = self.bench.borrow();
            let path = bench.editor().path();
            let hub = self.hub.borrow();
            let family = path.and_then(|path| hub.languages.family_of(path));
            let errors = path.map_or(0, |path| hub.languages.diagnostics(path).iter().filter(|d| d.error).count());
            // Việc nền của server đang phục vụ file này (đầu tiên theo mã việc).
            let busy = family.and_then(|family| {
                let tasks: Vec<&Task> = hub.languages.tasks().into_iter().filter(|task| task.family == family).collect();
                let first = tasks.first()?;
                Some(progress_text(first, tasks.len() - 1))
            });
            (family, errors, bench.root().to_path_buf(), busy)
        };
        let Some(family) = family else {
            self.asking = false;
            return Vec::new();
        };
        let on = self.hub.borrow().trusts(&root);
        let failed = on && self.hub.borrow().has_failed(family);
        let text = match (on, errors, busy) {
            _ if failed || !on => status_text(&self.hub.borrow(), &root, family),
            (false, _, _) => String::new(),
            (true, _, Some(what)) => tf("language.progress", &[label(family), &what]),
            (true, 0, None) => tf("language.on", &[label(family)]),
            (true, count, None) => tf("language.errors", &[label(family), &count.to_string()]),
        };
        ui.add_space(12.0);
        if ui.add(Label::new(text).selectable(false).sense(Sense::click())).clicked() && frame.can_click() {
            if failed {
                self.hub.borrow_mut().retry(family);
            } else {
                self.asking = !self.asking;
            }
        }
        if self.asking {
            let folder = root.display().to_string();
            egui::Window::new(t("language.title"))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::RIGHT_BOTTOM, vec2(-12.0, -36.0))
                .show(ui.ctx(), |ui| {
                    ui.set_max_width(360.0);
                    let question = if on { tf("language.ask_off", &[&folder]) } else { tf("language.ask_on", &[&folder]) };
                    ui.add(Label::new(question).wrap());
                    ui.horizontal(|ui| {
                        let yes = RichText::new(if on { t("language.turn_off") } else { t("language.turn_on") });
                        if ui.add(Button::new(yes)).clicked() {
                            if let Err(error) = self.hub.borrow_mut().set_trust(&root, !on) {
                                self.bench.borrow_mut().report(tf("language.trust_failed", &[&error]));
                            }
                            self.asking = false;
                        }
                        if ui.button(t("language.cancel")).clicked() {
                            self.asking = false;
                        }
                    });
                });
        }
        Vec::new()
    }
}
