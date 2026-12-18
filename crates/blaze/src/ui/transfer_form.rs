//! The Send files / Get files dialog (SSH mode).

use std::path::Path;

use egui::{
    Align, Button, Frame, Id, Key, Label, Layout, Modal, RichText, ScrollArea, Stroke, Ui, vec2,
};

use crate::app::{Action, App};
use crate::ssh::transfer::{Direction, TransferForm, shown_path};
use crate::theme::*;
use crate::ui::widgets::*;
use crate::workers::path_picker::Pick;

const WIDTH: f32 = 460.0;
/// The list of things to send scrolls past this height.
const LIST_HEIGHT: f32 = 132.0;

pub fn show(app: &mut App, ctx: &egui::Context, actions: &mut Vec<Action>) {
    let picking = app.path_picker_open();
    let home = app.home.clone();
    let Some(form) = app.transfer_form.as_mut() else {
        return;
    };
    let name = app
        .cfg
        .servers
        .iter()
        .find(|s| s.id == form.server)
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let t = colors_of(ctx.global_style().visuals.dark_mode);
    let frame = Frame::new()
        .fill(t.bg_panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(10)
        .inner_margin(22)
        .shadow(ctx.global_style().visuals.window_shadow);
    let modal = Modal::new(Id::unique("transfer-form"))
        .backdrop_color(t.backdrop)
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            title(ui, &heading(form.direction, &name), actions);
            ui.add_space(16.0);
            // While the system's own picker is open, this dialog waits for it.
            ui.add_enabled_ui(!picking, |ui| {
                match form.direction {
                    Direction::Send => send_fields(ui, form, home.as_deref(), actions),
                    Direction::Get => get_fields(ui, form, actions),
                }
                if let Some(error) = &form.error {
                    ui.add_space(10.0);
                    ui.label(RichText::new(error).color(t.error));
                }
                ui.add_space(16.0);
                footer(ui, form.direction, !picking, actions);
            });
        });
    if modal.should_close() && !picking {
        actions.push(Action::CloseTransferForm);
    }
}

/// "Send files to web-01" / "Get files from web-01".
fn heading(direction: Direction, server: &str) -> String {
    match direction {
        Direction::Send => format!("Send files to {server}"),
        Direction::Get => format!("Get files from {server}"),
    }
}

fn title(ui: &mut Ui, text: &str, actions: &mut Vec<Action>) {
    let t = colors(ui);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if close_button(ui).clicked() {
                actions.push(Action::CloseTransferForm);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(
                    Label::new(RichText::new(text).font(strong_font(18.0)).color(t.text))
                        .truncate(),
                );
            });
        });
    });
}

fn field_label(ui: &mut Ui, text: &str) {
    let t = colors(ui);
    ui.label(
        RichText::new(text)
            .font(strong_font(12.5))
            .color(t.text_secondary),
    );
    ui.add_space(2.0);
}

fn hint(ui: &mut Ui, text: &str) {
    let t = colors(ui);
    ui.add_space(4.0);
    ui.add(Label::new(RichText::new(text).size(SMALL_SIZE).color(t.text_faint)).wrap());
}

fn send_fields(
    ui: &mut Ui,
    form: &mut TransferForm,
    home: Option<&Path>,
    actions: &mut Vec<Action>,
) {
    let t = colors(ui);
    field_label(ui, "Files and folders to send");
    if form.items.is_empty() {
        ui.label(RichText::new("Nothing chosen yet.").color(t.text_faint));
    } else {
        ScrollArea::vertical()
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, item) in form.items.iter().enumerate() {
                    item_row(ui, i, &shown_path(item, home), actions);
                }
            });
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if outlined_button(ui, "Add files").clicked() {
            actions.push(Action::PickForTransfer(Pick::Files));
        }
        if outlined_button(ui, "Add a folder").clicked() {
            actions.push(Action::PickForTransfer(Pick::Folder));
        }
    });
    ui.add_space(14.0);
    field_label(ui, "Folder on the server");
    let remote = text_field(
        ui,
        &mut form.remote,
        mono_font(MONO_SIZE),
        WIDTH,
        "Documents/MOH",
    );
    if form.focus_remote {
        remote.request_focus();
        form.focus_remote = false;
    }
    hint(
        ui,
        "It must be there already. Leave blank for your home folder on the server. On a \
         Windows PC, Documents/MOH is a folder inside your user folder.",
    );
}

/// One chosen file or folder, with Remove on the right.
fn item_row(ui: &mut Ui, index: usize, path: &str, actions: &mut Vec<Action>) {
    let t = colors(ui);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if text_button(ui, "Remove", t.text_faint).clicked() {
                actions.push(Action::DropTransferItem(index));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(
                    Label::new(
                        RichText::new(path)
                            .font(mono_font(SMALL_SIZE))
                            .color(t.text),
                    )
                    .truncate(),
                )
                .on_hover_text(path);
            });
        });
    });
}

fn get_fields(ui: &mut Ui, form: &mut TransferForm, actions: &mut Vec<Action>) {
    field_label(ui, "File or folder on the server");
    let remote = text_field(
        ui,
        &mut form.remote,
        mono_font(MONO_SIZE),
        WIDTH,
        "Documents/report.docx",
    );
    if form.focus_remote {
        remote.request_focus();
        form.focus_remote = false;
    }
    hint(
        ui,
        "A path from your home folder on the server, or a full path. A folder comes with \
         everything inside it.",
    );
    ui.add_space(14.0);
    field_label(ui, "Save into");
    let gap = ui.spacing().item_spacing.x;
    let choose = 84.0;
    ui.horizontal(|ui| {
        text_field(
            ui,
            &mut form.into,
            mono_font(MONO_SIZE),
            WIDTH - choose - gap,
            "~/Downloads",
        );
        let button = Button::new(RichText::new("Choose").font(ui_font(UI_SIZE)))
            .min_size(vec2(choose, 34.0));
        if ui.add(button).clicked() {
            actions.push(Action::PickForTransfer(Pick::Folder));
        }
    });
}

fn footer(ui: &mut Ui, direction: Direction, keys: bool, actions: &mut Vec<Action>) {
    let t = colors(ui);
    let mut submit = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let text = match direction {
            Direction::Send => "Send",
            Direction::Get => "Get",
        };
        let start = Button::new(
            RichText::new(text)
                .font(strong_font(UI_SIZE))
                .color(t.on_accent),
        )
        .fill(t.accent)
        .corner_radius(RADIUS)
        .min_size(vec2(90.0, 34.0));
        if ui.add(start).clicked() {
            submit = true;
        }
        if text_button(ui, "Cancel", t.text_secondary).clicked() {
            actions.push(Action::CloseTransferForm);
        }
    });
    if keys && ui.input(|i| i.key_pressed(Key::Enter)) {
        submit = true;
    }
    if submit {
        actions.push(Action::StartTransfer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heading_names_the_direction_and_the_server() {
        assert_eq!(
            heading(Direction::Send, "Windows PC"),
            "Send files to Windows PC"
        );
        assert_eq!(
            heading(Direction::Get, "Windows PC"),
            "Get files from Windows PC"
        );
    }
}
