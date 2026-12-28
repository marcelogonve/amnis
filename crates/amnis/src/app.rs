//! Application state and the layout of the main window.

use std::{collections::VecDeque, path::PathBuf, sync::Arc, time::Duration};

use amnis_core::{
    Backend, Command, EngineState, Event, Settings, Snapshot, ThemeChoice, TorrentId,
    TorrentSource, format,
};
use eframe::egui::{
    self, Align, Align2, Area, CentralPanel, Context, FontId, Frame, Id, Key, LayerId, Layout,
    Margin, Modifiers, Order, Panel, Popup, RichText, Sense, Stroke, StrokeKind, TextEdit,
    ThemePreference, Ui, ViewportCommand, vec2,
};
use egui_phosphor::regular as icon;

use crate::{
    associations::Associations,
    platform,
    presentation::{self, Filter},
    theme::{self, GUTTER, Palette, STATUS_HEIGHT, TOOLBAR_HEIGHT},
    views::{
        add::{AddDialog, AddOutcome, Stage},
        inspector, list,
        remove::{RemoveDialog, RemoveOutcome},
        settings::{SettingsDialog, SettingsOutcome},
    },
    widgets::{self, Segment},
};

/// How long a notice stays on screen, in seconds.
const TOAST_SECONDS: f64 = 4.0;

/// Something the user asked for while a frame was being drawn.
///
/// Views only collect actions. They are carried out once the frame is laid
/// out, which keeps drawing free of side effects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Select(Option<TorrentId>),
    Pause(TorrentId),
    Resume(TorrentId),
    PauseAll,
    ResumeAll,
    /// Show the download in the file manager.
    Reveal(TorrentId),
    CopyMagnet(TorrentId),
    /// Copy `text`, described to the user as `what`.
    CopyText {
        text: String,
        what: &'static str,
    },
    /// Ask for confirmation before removing.
    AskRemove(TorrentId),
    SetFiles {
        id: TorrentId,
        files: Vec<usize>,
    },
    /// Open the dialog that asks for a link or file.
    OpenAdd,
    /// Let the user choose `.torrent` files.
    PickFile,
    OpenSettings,
}

struct Toast {
    text: String,
    problem: bool,
    /// Time, on the interface clock, at which the notice disappears.
    until: f64,
}

/// The Amnis window.
pub struct App {
    backend: Arc<dyn Backend>,
    settings: Settings,
    /// Where settings are saved, or `None` to keep them in memory only.
    settings_file: Option<PathBuf>,
    /// The way to have the system open torrents with Amnis, on the systems
    /// where the settings offer it.
    associations: Option<Box<dyn Associations>>,
    applied_theme: Option<ThemeChoice>,
    filter: Filter,
    search: String,
    focus_search: bool,
    selected: Option<TorrentId>,
    add: Option<AddDialog>,
    /// Sources waiting for the add dialog to become free.
    queued: VecDeque<TorrentSource>,
    remove: Option<RemoveDialog>,
    settings_dialog: Option<SettingsDialog>,
    toasts: Vec<Toast>,
    next_request: u64,
    /// The interface clock at the start of the current frame.
    now: f64,
    /// Whether the toolbar shares its space with the window buttons.
    integrated_title_bar: bool,
}

impl App {
    pub fn new(
        backend: Arc<dyn Backend>,
        settings: Settings,
        settings_file: Option<PathBuf>,
    ) -> Self {
        Self {
            backend,
            settings,
            settings_file,
            associations: None,
            applied_theme: None,
            filter: Filter::All,
            search: String::new(),
            focus_search: false,
            selected: None,
            add: None,
            queued: VecDeque::new(),
            remove: None,
            settings_dialog: None,
            toasts: Vec::new(),
            next_request: 1,
            now: 0.0,
            integrated_title_bar: platform::INTEGRATED_TITLE_BAR,
        }
    }

    /// Chooses whether the toolbar is laid out as part of the title bar,
    /// which by default follows the platform.
    pub fn with_integrated_title_bar(mut self, integrated: bool) -> Self {
        self.integrated_title_bar = integrated;
        self
    }

    /// Offers, in the settings, to have the system open torrent files and
    /// magnet links with Amnis.
    pub fn with_associations(mut self, associations: Box<dyn Associations>) -> Self {
        self.associations = Some(associations);
        self
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn selected(&self) -> Option<TorrentId> {
        self.selected
    }

    /// Starts adding a torrent, as if the user had provided `source`.
    ///
    /// If another torrent is already being added, this one waits its turn.
    pub fn open_source(&mut self, source: TorrentSource) {
        let busy = self.add.as_ref().is_some_and(|dialog| {
            matches!(dialog.stage, Stage::Resolving { .. } | Stage::Ready(_))
        });
        if busy {
            self.queued.push_back(source);
        } else {
            self.inspect(source);
        }
    }

    /// Draws the window. Call once per frame.
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|input| input.time);
        self.apply_theme(&ctx);
        self.process_events();

        let snapshot = self.backend.snapshot();
        if self
            .selected
            .is_some_and(|id| snapshot.torrent(id).is_none())
        {
            self.selected = None;
        }

        let mut actions = Vec::new();
        self.handle_input(&ctx, &snapshot, &mut actions);

        let palette = Palette::of(ui);
        let bar = Frame::new()
            .fill(palette.background)
            .inner_margin(Margin::symmetric(GUTTER as i8, 0));
        let toolbar_height = if self.integrated_title_bar {
            platform::INTEGRATED_TOOLBAR_HEIGHT
        } else {
            TOOLBAR_HEIGHT
        };
        Panel::top("toolbar")
            .exact_size(toolbar_height)
            .frame(bar)
            .show(ui, |ui| self.toolbar(ui, &snapshot, &mut actions));
        Panel::bottom("status")
            .exact_size(STATUS_HEIGHT)
            .frame(bar)
            .show(ui, |ui| status_bar(ui, &snapshot));
        if let Some(torrent) = self.selected.and_then(|id| snapshot.torrent(id)) {
            Panel::right("inspector")
                .exact_size(inspector::WIDTH)
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(palette.surface)
                        .inner_margin(Margin::same(GUTTER as i8)),
                )
                .show(ui, |ui| inspector::show(ui, torrent, &mut actions));
        }
        CentralPanel::default()
            .frame(Frame::new().fill(palette.background))
            .show(ui, |ui| {
                list::show(
                    ui,
                    &snapshot,
                    self.filter,
                    &self.search,
                    self.selected,
                    &mut actions,
                );
            });

        for action in actions {
            self.apply(&ctx, &snapshot, action);
        }
        self.dialogs(&ctx);
        self.show_toasts(&ctx);
        drop_overlay(&ctx);
    }

    fn apply_theme(&mut self, ctx: &Context) {
        if self.applied_theme == Some(self.settings.theme) {
            return;
        }
        ctx.set_theme(match self.settings.theme {
            ThemeChoice::System => ThemePreference::System,
            ThemeChoice::Light => ThemePreference::Light,
            ThemeChoice::Dark => ThemePreference::Dark,
        });
        self.applied_theme = Some(self.settings.theme);
    }

    fn process_events(&mut self) {
        for event in self.backend.poll_events() {
            match event {
                Event::Inspected(preview) => {
                    if let Some(dialog) = self.awaiting(preview.request) {
                        dialog.resolved(*preview);
                    }
                }
                Event::InspectFailed { request, error } => {
                    if let Some(dialog) = self.awaiting(request) {
                        dialog.failed(error);
                    }
                }
                Event::Added { .. } => {}
                Event::AlreadyAdded { name } => {
                    self.notify(format!("{name} is already in the list"));
                }
                Event::Completed { name, .. } => {
                    self.notify(format!("{name} finished downloading"));
                }
                Event::Error { action, message } => {
                    self.warn(format!(
                        "Could not {action}: {}",
                        presentation::first_line(&message)
                    ));
                }
            }
        }
    }

    /// The add dialog, if it is waiting for `request`.
    fn awaiting(&mut self, request: u64) -> Option<&mut AddDialog> {
        self.add.as_mut().filter(|dialog| {
            dialog.request == Some(request) && matches!(dialog.stage, Stage::Resolving { .. })
        })
    }

    fn handle_input(&mut self, ctx: &Context, snapshot: &Snapshot, actions: &mut Vec<Action>) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            match TorrentSource::from_path(&path) {
                Some(source) => self.open_source(source),
                None => self.warn("Only .torrent files can be added".to_owned()),
            }
        }

        let command = Modifiers::COMMAND;
        if ctx.input_mut(|input| input.consume_key(command, Key::O)) {
            actions.push(Action::PickFile);
        }
        if ctx.input_mut(|input| input.consume_key(command, Key::N)) {
            actions.push(Action::OpenAdd);
        }
        if ctx.input_mut(|input| input.consume_key(command, Key::Comma)) {
            actions.push(Action::OpenSettings);
        }
        if ctx.input_mut(|input| input.consume_key(command, Key::F)) {
            self.focus_search = true;
        }

        // The remaining shortcuts act on the list, so they stay out of the
        // way while a dialog is open or text is being typed.
        let dialog_open =
            self.add.is_some() || self.remove.is_some() || self.settings_dialog.is_some();
        if dialog_open || ctx.text_edit_focused() {
            return;
        }

        let pasted = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            match TorrentSource::parse(&text) {
                Some(source) => self.open_source(source),
                None => self.notify("The clipboard holds no magnet link or torrent".to_owned()),
            }
        }

        let visible: Vec<TorrentId> = snapshot
            .torrents
            .iter()
            .filter(|torrent| {
                self.filter.matches(torrent) && presentation::matches_search(torrent, &self.search)
            })
            .map(|torrent| torrent.id)
            .collect();
        let step = ctx.input(|input| {
            i32::from(input.key_pressed(Key::ArrowDown))
                - i32::from(input.key_pressed(Key::ArrowUp))
        });
        if step != 0 && !visible.is_empty() {
            let current = self
                .selected
                .and_then(|id| visible.iter().position(|other| *other == id));
            let next = match current {
                Some(index) => (index as i32 + step).clamp(0, visible.len() as i32 - 1) as usize,
                None if step > 0 => 0,
                None => visible.len() - 1,
            };
            actions.push(Action::Select(Some(visible[next])));
        }

        let Some(torrent) = self.selected.and_then(|id| snapshot.torrent(id)) else {
            return;
        };
        if ctx.input(|input| input.key_pressed(Key::Space)) {
            actions.push(if torrent.can_pause() {
                Action::Pause(torrent.id)
            } else {
                Action::Resume(torrent.id)
            });
        }
        if ctx.input(|input| input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace)) {
            actions.push(Action::AskRemove(torrent.id));
        }
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            actions.push(Action::Select(None));
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, snapshot: &Snapshot, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        if self.integrated_title_bar {
            // The bar doubles as the title bar. With the content drawn under
            // it the system no longer moves or zooms the window from there,
            // so the background does. It is added first, which gives the
            // controls on top of it priority.
            let background = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("window"),
                Sense::click_and_drag(),
            );
            if background.double_clicked() {
                platform::toggle_maximized(&ctx);
            } else if background.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        ui.horizontal_centered(|ui| {
            if self.integrated_title_bar && !fullscreen {
                ui.add_space(platform::WINDOW_BUTTONS_WIDTH - GUTTER);
            }

            let segments: Vec<Segment<'_, Filter>> = Filter::ALL
                .into_iter()
                .map(|filter| Segment {
                    value: filter,
                    label: filter.label(),
                    count: (filter != Filter::All).then(|| {
                        snapshot
                            .torrents
                            .iter()
                            .filter(|torrent| filter.matches(torrent))
                            .count()
                    }),
                })
                .collect();
            widgets::segmented(ui, &mut self.filter, &segments);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let more = widgets::icon_button(ui, icon::DOTS_THREE, "More");
                Popup::menu(&more).show(|ui| {
                    ui.set_min_width(170.0);
                    if ui.button("Pause all").clicked() {
                        actions.push(Action::PauseAll);
                        ui.close();
                    }
                    if ui.button("Resume all").clicked() {
                        actions.push(Action::ResumeAll);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Open torrent file…").clicked() {
                        actions.push(Action::PickFile);
                        ui.close();
                    }
                    if ui.button("Settings…").clicked() {
                        actions.push(Action::OpenSettings);
                        ui.close();
                    }
                });
                if widgets::accent_icon_button(ui, icon::PLUS, "Add torrent").clicked() {
                    actions.push(Action::OpenAdd);
                }
                ui.add_space(6.0);
                let width = (ui.available_width() - 24.0).clamp(0.0, 170.0);
                if width > 60.0 {
                    let search = ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text("Search")
                            .desired_width(width)
                            .margin(vec2(9.0, 5.0)),
                    );
                    if std::mem::take(&mut self.focus_search) {
                        search.request_focus();
                    }
                }
            });
        });
    }

    fn apply(&mut self, ctx: &Context, snapshot: &Snapshot, action: Action) {
        match action {
            Action::Select(id) => self.selected = id,
            Action::Pause(id) => self.backend.send(Command::Pause(id)),
            Action::Resume(id) => self.backend.send(Command::Resume(id)),
            Action::PauseAll => self.backend.send(Command::PauseAll),
            Action::ResumeAll => self.backend.send(Command::ResumeAll),
            Action::Reveal(id) => {
                if let Some(torrent) = snapshot.torrent(id)
                    && let Err(error) = platform::reveal(&torrent.info.primary_path())
                {
                    self.warn(format!("{error:#}"));
                }
            }
            Action::CopyMagnet(id) => {
                if let Some(torrent) = snapshot.torrent(id) {
                    ctx.copy_text(torrent.info.magnet.clone());
                    self.notify("Magnet link copied".to_owned());
                }
            }
            Action::CopyText { text, what } => {
                ctx.copy_text(text);
                self.notify(format!("{what} copied"));
            }
            Action::AskRemove(id) => {
                if let Some(torrent) = snapshot.torrent(id) {
                    self.remove = Some(RemoveDialog::new(id, torrent.info.name.clone()));
                }
            }
            Action::SetFiles { id, files } => self.backend.send(Command::SetFiles { id, files }),
            Action::OpenAdd => {
                if self.add.is_none() {
                    self.add = Some(AddDialog::asking(self.settings.download_dir.clone()));
                }
            }
            Action::PickFile => self.pick_files(),
            Action::OpenSettings => {
                if self.settings_dialog.is_none() {
                    let mut dialog = SettingsDialog::new(&self.settings);
                    if let Some(associations) = &self.associations {
                        dialog = dialog
                            .offering_to_open_torrents(associations.enabled(), associations.note());
                    }
                    self.settings_dialog = Some(dialog);
                }
            }
        }
    }

    fn pick_files(&mut self) {
        for path in platform::pick_torrent_files() {
            self.open_source(TorrentSource::File(path));
        }
    }

    /// Asks the engine what `source` contains and shows the dialog for it.
    fn inspect(&mut self, source: TorrentSource) {
        let request = self.next_request;
        self.next_request += 1;
        let label = source.label();
        self.backend.send(Command::Inspect { request, source });
        // A destination chosen in a dialog that is being replaced is kept.
        let destination = self
            .add
            .take()
            .map(|dialog| dialog.destination)
            .unwrap_or_else(|| self.settings.download_dir.clone());
        self.add = Some(AddDialog::resolving(request, label, destination));
    }

    /// Closes the add dialog and moves on to the next queued source.
    fn close_add(&mut self) {
        if let Some(dialog) = self.add.take()
            && let (Stage::Resolving { .. }, Some(request)) = (&dialog.stage, dialog.request)
        {
            self.backend.send(Command::CancelInspect { request });
        }
        if let Some(next) = self.queued.pop_front() {
            self.inspect(next);
        }
    }

    fn dialogs(&mut self, ctx: &Context) {
        if let Some(dialog) = &mut self.add {
            match dialog.show(ctx) {
                AddOutcome::Pending => {}
                AddOutcome::Cancel => self.close_add(),
                AddOutcome::Inspect(source) => self.inspect(source),
                AddOutcome::PickFile => self.pick_files(),
                AddOutcome::PickFolder => {
                    if let Some(folder) = platform::pick_folder(&dialog.destination) {
                        dialog.destination = folder;
                    }
                }
                AddOutcome::Download => {
                    if let Some(dialog) = self.add.take() {
                        let only_files = dialog.only_files();
                        if let Stage::Ready(preview) = dialog.stage {
                            let request =
                                preview.into_request(&dialog.destination, only_files, false);
                            self.backend.send(Command::Add(request));
                        }
                    }
                    self.close_add();
                }
            }
        }

        if let Some(dialog) = &mut self.remove {
            match dialog.show(ctx) {
                RemoveOutcome::Pending => {}
                RemoveOutcome::Cancel => self.remove = None,
                RemoveOutcome::Confirm => {
                    let (id, delete_files) = (dialog.id, dialog.delete_files);
                    self.backend.send(Command::Remove { id, delete_files });
                    if self.selected == Some(id) {
                        self.selected = None;
                    }
                    self.remove = None;
                }
            }
        }

        if let Some(dialog) = &mut self.settings_dialog {
            let outcome = dialog.show(ctx);
            let mut problem = None;
            match outcome {
                SettingsOutcome::PickFolder => {
                    if let Some(folder) = platform::pick_folder(&dialog.draft.download_dir) {
                        dialog.draft.download_dir = folder;
                    }
                }
                SettingsOutcome::OpenTorrents(wanted) => {
                    if let Some(associations) = &mut self.associations {
                        if let Err(error) = associations.set_enabled(wanted) {
                            problem = Some(format!(
                                "Could not change which application opens torrents: {error:#}"
                            ));
                        }
                        // The switch shows what the system says, whatever
                        // was asked of it.
                        dialog.set_opens_torrents(associations.enabled());
                    }
                }
                SettingsOutcome::Pending | SettingsOutcome::Close => {}
            }
            let draft = dialog.draft.clone();
            if outcome == SettingsOutcome::Close {
                self.settings_dialog = None;
            }
            if draft != self.settings {
                self.update_settings(draft);
            }
            if let Some(problem) = problem {
                self.warn(problem);
            }
        }
    }

    /// Makes new settings take effect and saves them.
    fn update_settings(&mut self, settings: Settings) {
        let old = std::mem::replace(&mut self.settings, settings);
        let new = &self.settings;
        if old.download_limit_kbps != new.download_limit_kbps
            || old.upload_limit_kbps != new.upload_limit_kbps
        {
            self.backend.send(Command::SetLimits {
                download: new.download_limit_bps(),
                upload: new.upload_limit_bps(),
            });
        }
        if old.seed_after_completion != new.seed_after_completion {
            self.backend
                .send(Command::SetSeedAfterCompletion(new.seed_after_completion));
        }
        if let Some(path) = &self.settings_file
            && let Err(error) = self.settings.save(path)
        {
            self.warn(format!("Could not save settings: {error:#}"));
        }
    }

    fn notify(&mut self, text: String) {
        self.toast(text, false);
    }

    fn warn(&mut self, text: String) {
        self.toast(text, true);
    }

    fn toast(&mut self, text: String, problem: bool) {
        // Repeating a notice restarts its timer instead of stacking it.
        self.toasts.retain(|toast| toast.text != text);
        self.toasts.push(Toast {
            text,
            problem,
            until: self.now + TOAST_SECONDS,
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    fn show_toasts(&mut self, ctx: &Context) {
        let now = self.now;
        self.toasts.retain(|toast| toast.until > now);
        let Some(soonest) = self.toasts.iter().map(|toast| toast.until).reduce(f64::min) else {
            return;
        };
        ctx.request_repaint_after(Duration::from_secs_f64((soonest - now).max(0.0)));

        let palette = Palette::for_theme(ctx.theme());
        Area::new(Id::unique("toasts"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -(STATUS_HEIGHT + 14.0)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    for toast in &self.toasts {
                        // Notices invert the theme so they stand out on it.
                        let (fill, color) = if toast.problem {
                            (palette.danger, palette.on_accent)
                        } else {
                            (palette.text, palette.background)
                        };
                        Frame::new()
                            .fill(fill)
                            .corner_radius(9)
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(420.0);
                                ui.label(RichText::new(&toast.text).color(color));
                            });
                    }
                });
            });
    }
}

fn status_bar(ui: &mut Ui, snapshot: &Snapshot) {
    let palette = Palette::of(ui);
    let small = |text: String, color| RichText::new(text).size(11.5).color(color);
    ui.horizontal_centered(|ui| {
        match (&snapshot.state, &snapshot.warning) {
            (EngineState::Starting, _) => {
                ui.label(small("Starting…".to_owned(), palette.text_muted));
            }
            (EngineState::Failed(_), _) => {
                ui.label(small("Not running".to_owned(), palette.danger));
            }
            (EngineState::Running, Some(warning)) => {
                ui.label(small(warning.clone(), palette.warning));
            }
            (EngineState::Running, None) => {
                ui.label(small(
                    presentation::torrents(snapshot.torrents.len()),
                    palette.text_muted,
                ));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let speeds = format!(
                "↓ {}    ↑ {}",
                format::speed(snapshot.download_speed),
                format::speed(snapshot.upload_speed)
            );
            let response = ui.label(small(speeds, palette.text_muted));
            let mut details = Vec::new();
            if let Some(port) = snapshot.listen_port {
                details.push(format!("Listening on port {port}"));
            }
            if let Some(nodes) = snapshot.dht_nodes {
                details.push(format!("{nodes} DHT nodes"));
            }
            if !details.is_empty() {
                response.on_hover_text(details.join(" · "));
            }
        });
    });
}

/// Covers the window with a hint while files are dragged over it.
fn drop_overlay(ctx: &Context) {
    if ctx.input(|input| input.raw.hovered_files.is_empty()) {
        return;
    }
    let palette = Palette::for_theme(ctx.theme());
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("drop-overlay")));
    painter.rect_filled(rect, 0.0, palette.background.gamma_multiply(0.94));
    painter.rect_stroke(
        rect.shrink(14.0),
        14.0,
        Stroke::new(2.0, palette.accent),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center() - vec2(0.0, 16.0),
        Align2::CENTER_CENTER,
        icon::DOWNLOAD_SIMPLE,
        theme::icon_font(34.0),
        palette.accent,
    );
    painter.text(
        rect.center() + vec2(0.0, 22.0),
        Align2::CENTER_CENTER,
        "Drop to add torrent",
        FontId::proportional(15.0),
        palette.text,
    );
}
