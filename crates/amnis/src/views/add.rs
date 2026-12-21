//! The dialog that takes a torrent from a link or file to a download.

use std::path::PathBuf;

use amnis_core::{Preview, TorrentSource, format};
use eframe::egui::{
    Align, Context, Key, Label, Layout, RichText, ScrollArea, Sense, TextEdit, TextWrapMode, Ui,
    vec2,
};

use crate::{
    platform, presentation,
    theme::{self, Palette},
    views::{dialog, dialog_title},
    widgets,
};

const WIDTH: f32 = 460.0;
const FILE_ROW: f32 = 26.0;

/// Where the dialog is in its flow.
pub enum Stage {
    /// Waiting for the user to provide a link or choose a file.
    Input,
    /// Waiting for the engine to resolve what the source contains.
    Resolving {
        label: String,
    },
    /// The contents are known and the user can choose what to download.
    Ready(Box<Preview>),
    Failed {
        label: String,
        error: String,
    },
}

pub struct AddDialog {
    /// The inspection this dialog is waiting for or showing.
    pub request: Option<u64>,
    pub stage: Stage,
    /// What the user typed or pasted as the source.
    pub input: String,
    /// Folder the torrent will be saved under.
    pub destination: PathBuf,
    /// Whether each file is selected, indexed like the preview's files.
    pub selection: Vec<bool>,
    focus_input: bool,
    rejected: bool,
}

/// What the user did with the dialog this frame.
pub enum AddOutcome {
    /// Nothing that the application needs to act on.
    Pending,
    Cancel,
    /// Resolve the contents of a source.
    Inspect(TorrentSource),
    /// Let the user choose a `.torrent` file.
    PickFile,
    /// Let the user choose another destination folder.
    PickFolder,
    /// Start the download as configured.
    Download,
}

impl AddDialog {
    /// A dialog asking for a link or file.
    pub fn asking(destination: PathBuf) -> Self {
        Self {
            request: None,
            stage: Stage::Input,
            input: String::new(),
            destination,
            selection: Vec::new(),
            focus_input: true,
            rejected: false,
        }
    }

    /// A dialog already waiting for `request` to resolve.
    pub fn resolving(request: u64, label: String, destination: PathBuf) -> Self {
        Self {
            request: Some(request),
            stage: Stage::Resolving { label },
            ..Self::asking(destination)
        }
    }

    /// Moves to the stage where the contents are shown.
    pub fn resolved(&mut self, preview: Preview) {
        self.selection = match &preview.preselected {
            Some(indices) => {
                let mut selection = vec![false; preview.files.len()];
                for index in indices {
                    if let Some(selected) = selection.get_mut(*index) {
                        *selected = true;
                    }
                }
                selection
            }
            None => vec![true; preview.files.len()],
        };
        self.stage = Stage::Ready(Box::new(preview));
    }

    pub fn failed(&mut self, error: String) {
        let label = match &self.stage {
            Stage::Resolving { label } => label.clone(),
            _ => String::new(),
        };
        self.stage = Stage::Failed { label, error };
    }

    /// The file indices to download, or `None` when that is all of them.
    pub fn only_files(&self) -> Option<Vec<usize>> {
        let Stage::Ready(preview) = &self.stage else {
            return None;
        };
        let wanted: Vec<usize> = visible_files(preview)
            .filter(|index| self.selection.get(*index).copied().unwrap_or(false))
            .collect();
        (wanted.len() < visible_files(preview).count()).then_some(wanted)
    }

    pub fn show(&mut self, ctx: &Context) -> AddOutcome {
        let (outcome, dismissed) = dialog(ctx, "add-torrent", WIDTH, |ui| match &self.stage {
            Stage::Input => self.input_stage(ui),
            Stage::Resolving { label } => resolving_stage(ui, label),
            Stage::Ready(_) => self.ready_stage(ui),
            Stage::Failed { label, error } => failed_stage(ui, label, error),
        });
        match outcome {
            AddOutcome::Pending if dismissed => AddOutcome::Cancel,
            outcome => outcome,
        }
    }

    fn input_stage(&mut self, ui: &mut Ui) -> AddOutcome {
        let palette = Palette::of(ui);
        let mut outcome = AddOutcome::Pending;
        dialog_title(ui, "Add torrent");
        ui.add_space(10.0);

        let field = ui.add(
            TextEdit::singleline(&mut self.input)
                .hint_text("Magnet link, web address or info hash")
                .desired_width(f32::INFINITY)
                .margin(vec2(10.0, 8.0)),
        );
        if std::mem::take(&mut self.focus_input) {
            field.request_focus();
        }
        if field.changed() {
            self.rejected = false;
        }
        let submitted = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));

        if self.rejected {
            ui.add_space(2.0);
            ui.label(
                RichText::new("That is not a magnet link, web address or info hash.")
                    .size(11.5)
                    .color(palette.danger),
            );
        }

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if widgets::secondary_button(ui, "Choose file…").clicked() {
                outcome = AddOutcome::PickFile;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !self.input.trim().is_empty();
                let go = ui
                    .add_enabled_ui(ready, |ui| widgets::primary_button(ui, "Continue"))
                    .inner
                    .clicked();
                if widgets::secondary_button(ui, "Cancel").clicked() {
                    outcome = AddOutcome::Cancel;
                }
                if (go || submitted) && ready {
                    match TorrentSource::parse(&self.input) {
                        Some(source) => outcome = AddOutcome::Inspect(source),
                        None => {
                            self.rejected = true;
                            self.focus_input = true;
                        }
                    }
                }
            });
        });
        outcome
    }

    fn ready_stage(&mut self, ui: &mut Ui) -> AddOutcome {
        let Stage::Ready(preview) = &self.stage else {
            return AddOutcome::Pending;
        };
        let palette = Palette::of(ui);
        let mut outcome = AddOutcome::Pending;
        let files: Vec<usize> = visible_files(preview).collect();

        ui.add(Label::new(theme::semibold(&preview.name).size(16.0)).wrap_mode(TextWrapMode::Wrap));
        widgets::muted(
            ui,
            format!(
                "{} · {}",
                format::bytes(preview.total_bytes),
                presentation::files(files.len())
            ),
        );

        if preview.already_added {
            ui.add_space(12.0);
            ui.label(RichText::new("This torrent is already in your list.").color(palette.warning));
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_button(ui, "Close").clicked() {
                    outcome = AddOutcome::Cancel;
                }
            });
            return outcome;
        }

        ui.add_space(14.0);
        widgets::section(ui, "Save to");
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::secondary_button(ui, "Change…").clicked() {
                    outcome = AddOutcome::PickFolder;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let target = preview.output_dir(&self.destination);
                    let shown = presentation::short_path(&target, platform::home_dir().as_deref());
                    ui.add(Label::new(theme::medium(shown)).truncate())
                        .on_hover_text(target.display().to_string());
                });
            });
        });

        if files.len() > 1 {
            ui.add_space(12.0);
            let all = files
                .iter()
                .all(|index| self.selection.get(*index).copied().unwrap_or(false));
            ui.horizontal(|ui| {
                widgets::section(ui, "Files");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if all { "Select none" } else { "Select all" };
                    let toggle = ui.add(
                        Label::new(RichText::new(label).size(11.5).color(palette.accent))
                            .sense(Sense::click()),
                    );
                    if toggle.clicked() {
                        for index in &files {
                            if let Some(selected) = self.selection.get_mut(*index) {
                                *selected = !all;
                            }
                        }
                    }
                });
            });
            ui.add_space(2.0);
            let selection = &mut self.selection;
            // Half a row hints that the list continues below.
            let room = ui.ctx().content_rect().height() - 330.0;
            ScrollArea::vertical()
                .max_height(room.clamp(FILE_ROW * 2.5, FILE_ROW * 7.5))
                .auto_shrink([false, true])
                .show_rows(ui, FILE_ROW, files.len(), |ui, rows| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in rows {
                        let index = files[row];
                        let file = &preview.files[index];
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), FILE_ROW),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(format::bytes(file.length))
                                        .size(11.5)
                                        .color(palette.text_muted),
                                );
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    if let Some(selected) = selection.get_mut(index) {
                                        widgets::checkbox(ui, selected, &file.path);
                                    }
                                });
                            },
                        );
                    }
                });
        }

        let selected_bytes: u64 = files
            .iter()
            .filter(|index| self.selection.get(**index).copied().unwrap_or(false))
            .map(|index| preview.files[*index].length)
            .sum();
        let anything = files
            .iter()
            .any(|index| self.selection.get(*index).copied().unwrap_or(false));

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if files.len() > 1 {
                widgets::muted(ui, format!("{} selected", format::bytes(selected_bytes)));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let download = ui
                    .add_enabled_ui(anything, |ui| widgets::primary_button(ui, "Download"))
                    .inner;
                if download.clicked() {
                    outcome = AddOutcome::Download;
                }
                if widgets::secondary_button(ui, "Cancel").clicked() {
                    outcome = AddOutcome::Cancel;
                }
            });
        });
        outcome
    }
}

fn resolving_stage(ui: &mut Ui, label: &str) -> AddOutcome {
    let mut outcome = AddOutcome::Pending;
    dialog_title(ui, "Add torrent");
    if !label.is_empty() {
        ui.add(Label::new(RichText::new(label).color(Palette::of(ui).text_muted)).truncate());
    }
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label("Fetching torrent details…");
    });
    ui.add_space(2.0);
    ui.label(
        RichText::new("Magnet links can take a moment while peers are found.")
            .size(11.5)
            .color(Palette::of(ui).text_muted),
    );
    ui.add_space(16.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::secondary_button(ui, "Cancel").clicked() {
            outcome = AddOutcome::Cancel;
        }
    });
    outcome
}

fn failed_stage(ui: &mut Ui, label: &str, error: &str) -> AddOutcome {
    let palette = Palette::of(ui);
    let mut outcome = AddOutcome::Pending;
    dialog_title(ui, "Could not add torrent");
    if !label.is_empty() {
        ui.add(Label::new(RichText::new(label).color(palette.text_muted)).truncate());
    }
    ui.add_space(10.0);
    ui.add(
        Label::new(RichText::new(presentation::first_line(error)).color(palette.danger))
            .wrap_mode(TextWrapMode::Wrap),
    );
    ui.add_space(16.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::primary_button(ui, "Close").clicked() {
            outcome = AddOutcome::Cancel;
        }
    });
    outcome
}

/// Indices of the files a user can see and choose, which excludes padding.
fn visible_files(preview: &Preview) -> impl Iterator<Item = usize> + '_ {
    preview
        .files
        .iter()
        .enumerate()
        .filter(|(_, file)| !file.padding)
        .map(|(index, _)| index)
}
