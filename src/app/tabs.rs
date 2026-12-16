//! Document tabs. The active tab's state lives in the ordinary [`Editor`]
//! fields, so the rest of the editor works on one document at a time; each
//! inactive tab keeps its per-document state in a [`TabState`]. Switching tabs
//! finishes pending edits and drags, cancels unfinished gestures and swaps the
//! states. Closing a tab with unsaved work goes through the unsaved-changes
//! dialog; quitting visits every unsaved tab in turn.
use super::*;

/// One open document in the tab bar. The active tab's state is in the editor.
pub(super) struct Tab {
    /// Stable identifier, so pending actions and downloads survive reordering.
    pub(super) id: u64,
    /// Stashed state of an inactive tab; `None` for the active tab.
    state: Option<Box<TabState>>,
}

impl Tab {
    pub(super) fn active(id: u64) -> Self {
        Self { id, state: None }
    }
}

/// Per-document editor state kept while a tab is inactive.
struct TabState {
    document: Document,
    path: Option<PathBuf>,
    saved: Circuit,
    file_stamp: Option<(SystemTime, u64)>,
    external_changed: bool,
    history: History,
    selected: BTreeSet<u64>,
    selected_wire: Option<usize>,
    selected_bends: BTreeSet<(usize, usize)>,
    last_paste: String,
    paste_count: u32,
    last_paste_anchor: Option<Point>,
    fsm_ui: fsm::FsmUi,
}

/// Summary of an open tab for the tab bar and embedders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabInfo {
    /// File name, or the diagram title for unnamed documents.
    pub title: String,
    /// Document path or host-managed download name; `None` when unnamed.
    pub path: Option<PathBuf>,
    /// Whether the diagram differs from its last saved snapshot.
    pub dirty: bool,
    /// Whether this is the tab being edited.
    pub active: bool,
}

fn tab_title(document: &Document, path: Option<&PathBuf>) -> String {
    path.and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .or_else(|| Some(document.circuit.title.trim().to_owned()).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| "Untitled".into())
}

impl Editor {
    /// Open tabs in display order.
    pub fn tabs(&self) -> Vec<TabInfo> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| match &tab.state {
                Some(state) => TabInfo {
                    title: tab_title(&state.document, state.path.as_ref()),
                    path: state.path.clone(),
                    dirty: state.document.circuit != state.saved,
                    active: false,
                },
                None => TabInfo {
                    title: tab_title(&self.document, self.path.as_ref()),
                    path: self.path.clone(),
                    dirty: self.dirty() || self.edit_before.is_some(),
                    active: index == self.active_tab,
                },
            })
            .collect()
    }

    /// Index of the active tab in [`Self::tabs`].
    pub fn active_tab(&self) -> usize {
        self.active_tab
    }

    /// Whether any open tab has unsaved diagram changes. Hosts use this before
    /// closing the window or page.
    pub fn has_unsaved_changes(&self) -> bool {
        self.tabs().iter().any(|tab| tab.dirty)
    }

    pub(super) fn active_tab_id(&self) -> u64 {
        self.tabs[self.active_tab].id
    }

    /// Whether the tab with `id` has unsaved changes.
    pub(super) fn tab_dirty(&self, id: u64) -> bool {
        self.tab_index(id)
            .is_some_and(|index| self.tabs()[index].dirty)
    }

    fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Make tab `index` active. Pending edits and drags in the current tab are
    /// finished and unfinished gestures are cancelled; selection and undo history
    /// stay with each tab. Out-of-range indices, and requests while a dialog is
    /// open, are ignored.
    pub fn switch_tab(&mut self, index: usize) {
        if index == self.active_tab || index >= self.tabs.len() || self.modal_open() {
            return;
        }
        let state = self.take_tab_state();
        self.tabs[self.active_tab].state = Some(Box::new(state));
        let incoming = self.tabs[index]
            .state
            .take()
            .expect("inactive tabs keep their state");
        self.restore_tab_state(*incoming);
        self.active_tab = index;
        self.check_external_file();
    }

    /// Switch to the next tab, or the previous one with `backwards`, wrapping around.
    pub(super) fn cycle_tab(&mut self, backwards: bool) {
        let count = self.tabs.len();
        let next = if backwards {
            (self.active_tab + count - 1) % count
        } else {
            (self.active_tab + 1) % count
        };
        self.switch_tab(next);
    }

    /// Close tab `index`. A tab with unsaved changes becomes active and asks
    /// whether to save first; the tab closes only after saving or discarding.
    /// Closing the last tab leaves one empty logic circuit.
    pub fn close_tab(&mut self, index: usize) {
        let Some(tab) = self.tabs().into_iter().nth(index) else {
            return;
        };
        let id = self.tabs[index].id;
        if tab.dirty {
            // Show the document whose changes the prompt is about.
            self.switch_tab(index);
        }
        self.request(Pending::CloseTab { id, quit: false });
    }

    /// Close the tab with `id` without asking. The confirmation flow calls this.
    pub(super) fn remove_tab(&mut self, id: u64) {
        let Some(index) = self.tab_index(id) else {
            return;
        };
        if self.tabs.len() == 1 {
            self.replace(Document::new(Circuit::empty()), None);
            return;
        }
        if index != self.active_tab {
            self.tabs.remove(index);
            if index < self.active_tab {
                self.active_tab -= 1;
            }
            return;
        }
        let next = if index + 1 < self.tabs.len() {
            index + 1
        } else {
            index - 1
        };
        self.switch_tab(next);
        self.tabs.remove(index);
        if index < self.active_tab {
            self.active_tab -= 1;
        }
    }

    /// Ask to quit: visit each tab with unsaved changes through the save prompt,
    /// then set [`Self::should_quit`]. Cancelling any prompt stops quitting.
    pub(super) fn quit_next(&mut self) {
        let unsaved = self.tabs().iter().position(|tab| tab.dirty);
        match unsaved {
            None => self.should_quit = true,
            Some(index) => {
                let id = self.tabs[index].id;
                self.switch_tab(index);
                self.request(Pending::CloseTab { id, quit: true });
            }
        }
    }

    /// Show `document` in a new tab. Opening into an untouched, unnamed tab
    /// replaces it instead when `reuse_blank` is set.
    pub(super) fn open_tab(
        &mut self,
        document: Document,
        path: Option<PathBuf>,
        reuse_blank: bool,
    ) {
        let blank = self.path.is_none()
            && !self.dirty()
            && !self.history.can_undo()
            && !self.history.can_redo()
            && self.edit_before.is_none();
        if !(reuse_blank && blank) {
            let state = self.take_tab_state();
            self.tabs[self.active_tab].state = Some(Box::new(state));
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            self.active_tab += 1;
            self.tabs.insert(self.active_tab, Tab::active(id));
        }
        self.replace(document, path);
    }

    /// Index of an open tab showing the native file `path`.
    pub(super) fn tab_with_path(&self, path: &Path) -> Option<usize> {
        if self.external_files.is_some() {
            return None;
        }
        let wanted = canonical_path(path).ok();
        let same = |other: &Option<PathBuf>| {
            other.as_deref().is_some_and(|other| {
                other == path || (wanted.is_some() && canonical_path(other).ok() == wanted)
            })
        };
        self.tabs
            .iter()
            .enumerate()
            .position(|(index, tab)| match &tab.state {
                Some(state) => same(&state.path),
                None => index == self.active_tab && same(&self.path),
            })
    }

    /// Mark the tab with `id` saved as `snapshot` under `path`; used when a
    /// host acknowledges a download after the user switched tabs.
    pub(super) fn mark_tab_saved(&mut self, id: u64, snapshot: Circuit, path: PathBuf) -> bool {
        let Some(index) = self.tab_index(id) else {
            return false;
        };
        match &mut self.tabs[index].state {
            Some(state) => {
                state.saved = snapshot;
                state.path = Some(path);
            }
            None => {
                self.saved = snapshot;
                self.path = Some(path);
            }
        }
        true
    }

    fn take_tab_state(&mut self) -> TabState {
        self.finish_edit();
        self.finish_drag();
        self.set_mode(CanvasMode::Select);
        self.fit_requested = false;
        TabState {
            document: std::mem::replace(&mut self.document, Document::new(Circuit::empty())),
            path: self.path.take(),
            saved: std::mem::take(&mut self.saved),
            file_stamp: self.file_stamp.take(),
            external_changed: std::mem::take(&mut self.external_changed),
            history: std::mem::take(&mut self.history),
            selected: std::mem::take(&mut self.selected),
            selected_wire: self.selected_wire.take(),
            selected_bends: std::mem::take(&mut self.selected_bends),
            last_paste: std::mem::take(&mut self.last_paste),
            paste_count: std::mem::take(&mut self.paste_count),
            last_paste_anchor: self.last_paste_anchor.take(),
            fsm_ui: std::mem::take(&mut self.fsm_ui),
        }
    }

    fn restore_tab_state(&mut self, state: TabState) {
        let TabState {
            document,
            path,
            saved,
            file_stamp,
            external_changed,
            history,
            selected,
            selected_wire,
            selected_bends,
            last_paste,
            paste_count,
            last_paste_anchor,
            fsm_ui,
        } = state;
        self.document = document;
        self.path = path;
        self.saved = saved;
        self.file_stamp = file_stamp;
        self.external_changed = external_changed;
        self.history = history;
        self.selected = selected;
        self.selected_wire = selected_wire;
        self.selected_bends = selected_bends;
        self.last_paste = last_paste;
        self.paste_count = paste_count;
        self.last_paste_anchor = last_paste_anchor;
        self.fsm_ui = fsm_ui;
        self.apply_remembered_theme();
        self.status = format!(
            "{} · {}",
            tab_title(&self.document, self.path.as_ref()),
            self.status
        );
    }

    /// Tab bar below the toolbar: click to switch, × or middle-click to close,
    /// ● marks unsaved changes and + creates a document.
    pub(super) fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let mut switch = None;
        let mut close = None;
        egui::ScrollArea::horizontal()
            .id_salt("tab_bar")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, tab) in self.tabs().into_iter().enumerate() {
                        let text = format!("{}{}", if tab.dirty { "● " } else { "" }, tab.title);
                        let hover = tab
                            .path
                            .as_ref()
                            .map_or_else(|| tab.title.clone(), |path| path.display().to_string());
                        let response = ui.selectable_label(tab.active, text).on_hover_text(hover);
                        if response.clicked() {
                            switch = Some(index);
                        }
                        if response.middle_clicked() {
                            close = Some(index);
                        }
                        if ui
                            .add(egui::Button::new("×").frame(false).small())
                            .on_hover_text("Close tab (Ctrl+W)")
                            .clicked()
                        {
                            close = Some(index);
                        }
                        ui.separator();
                    }
                    if ui
                        .add(egui::Button::new("+").frame(false))
                        .on_hover_text("New document (Ctrl+N)")
                        .clicked()
                    {
                        self.new_dialog = true;
                    }
                });
            });
        if let Some(index) = close {
            self.close_tab(index);
        } else if let Some(index) = switch {
            self.switch_tab(index);
        }
    }
}
