//! Audition a cube on the selected clip without editing the project.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use vv_core::{ClipFilter, FilterKind, lut::LutFile};

enum Loaded {
    Files(Vec<PathBuf>),
    Cube(LutFile),
}

#[derive(Default)]
pub(crate) struct Browser {
    root: Option<PathBuf>,
    files: Vec<PathBuf>,
    chosen: Option<PathBuf>,
    file: Option<LutFile>,
    loading: Option<mpsc::Receiver<Result<Loaded, String>>>,
    error: Option<String>,
    audition: bool,
    embed: bool,
    pub preview: Option<((usize, ClipId), LutFile)>,
}

fn list(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let path = entry.path();
            if ty.is_dir() {
                dirs.push(path);
            } else if ty.is_file()
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("cube"))
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn append(filters: &mut Vec<ClipFilter>, file: LutFile) {
    let id = (0..=u32::MAX)
        .find(|id| !filters.iter().any(|f| f.kind == FilterKind::Lut(*id)))
        .unwrap();
    let mut filter = ClipFilter::new(FilterKind::Lut(id));
    filter.lut = Some(file);
    filters.push(filter);
}

impl Browser {
    fn start(&mut self, work: impl FnOnce() -> Result<Loaded, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.file = None;
        self.error = None;
        self.loading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.loading else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(e) => self.error = Some(e.to_string()),
            Ok(Err(e)) => self.error = Some(e),
            Ok(Ok(Loaded::Files(files))) => self.files = files,
            Ok(Ok(Loaded::Cube(file))) => self.file = Some(file),
        }
        self.loading = None;
    }

    pub fn preview_clip(&self, track: usize, clip: &vv_core::Clip) -> Option<vv_core::Clip> {
        let (target, file) = self.preview.as_ref()?;
        if *target != (track, clip.id) {
            return None;
        }
        let mut copy = clip.clone();
        append(&mut copy.effects.filters, file.clone());
        Some(copy)
    }
}

impl VenturiApp {
    pub(crate) fn show_luts(&mut self, ui: &mut egui::Ui, query: &str) {
        let root = self
            .settings
            .lut_dir
            .clone()
            .or_else(|| library::Library::default_root().map(|p| p.with_file_name("luts")));
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("lut.folder")).clicked() {
                self.spawn_file_dialog(project_io::DialogKind::LutFolder, |dlg| dlg.pick_folder());
            }
            refresh = ui.button(t!("lut.refresh")).clicked();
        });
        let Some(root) = root else { return };
        ui.weak(root.to_string_lossy());
        let state = &mut self.effects_panel.luts;
        if refresh || state.root.as_ref() != Some(&root) {
            *state = Browser {
                root: Some(root.clone()),
                audition: true,
                ..Default::default()
            };
            let folder = root.clone();
            state.start(move || list(&folder).map(Loaded::Files).map_err(|e| e.to_string()));
        }
        state.poll();
        if state.loading.is_some() {
            ui.spinner();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(32));
        }
        if let Some(message) = &state.error {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        ui.checkbox(&mut state.audition, t!("lut.preview"));
        ui.checkbox(&mut state.embed, t!("lut.embed"));
        let target = self.timeline_id.and_then(|id| {
            let tl = &self.session.project.timelines[id];
            let mut selected =
                self.timeline_state
                    .selected
                    .iter()
                    .copied()
                    .filter(|&(track, _)| {
                        tl.tracks
                            .get(track)
                            .is_some_and(|t| t.kind == vv_core::TrackKind::Video)
                    });
            let (index, clip_id) = selected.next()?;
            let clip = tl.clip(index, clip_id)?;
            (selected.next().is_none() && !tl.is_locked(index) && !clip.is_adjustment())
                .then_some((id, index, clip_id))
        });
        if target.is_none() {
            ui.weak(t!("lut.select"));
        }
        if let (Some((timeline, track, clip_id)), Some(file)) = (target, state.file.as_ref()) {
            let selected_file = || {
                if state.embed {
                    file.embedded().unwrap()
                } else {
                    file.clone()
                }
            };
            let tl = &self.session.project.timelines[timeline];
            let filters = &tl.clip(track, clip_id).unwrap().effects.filters;
            let mut edit = None;
            if ui.button(t!("lut.append")).clicked() {
                let mut next = filters.clone();
                append(&mut next, selected_file());
                edit = Some(next);
            } else {
                for (i, filter) in filters.iter().enumerate() {
                    if let Some(old) = &filter.lut
                        && ui
                            .button(t!("lut.replace", index = i + 1, name = &old.name))
                            .clicked()
                    {
                        let mut next = filters.clone();
                        next[i].lut = Some(selected_file());
                        edit = Some(next);
                    }
                }
            }
            if let Some(filters) = edit {
                state.audition = false;
                self.apply_effect_changes(
                    vec![set_filters((timeline, track, clip_id), filters)],
                    false,
                );
                return;
            }
            if state.audition
                && !self.preview_paused_for_export
                && self.browsing.is_none()
                && tl.tracks[track]
                    .crossing_at(self.timeline_state.playhead)
                    .is_none()
            {
                state.preview = Some(((track, clip_id), file.clone()));
            }
        }
        ui.separator();
        if state.loading.is_some() {
            return;
        }
        let mut clicked = None;
        for path in &state.files {
            let label = path.strip_prefix(&root).unwrap_or(path).to_string_lossy();
            if media_pool::matches_search(&label, query)
                && ui
                    .selectable_label(state.chosen.as_ref() == Some(path), label.as_ref())
                    .clicked()
            {
                clicked = Some(path.clone());
            }
        }
        if let Some(path) = clicked {
            state.chosen = Some(path.clone());
            state.preview = None;
            state.audition = true;
            state.start(move || LutFile::link(&root, &path).map(Loaded::Cube));
        }
    }
}

#[cfg(test)]
#[path = "tests/lut_browser.rs"]
mod tests;
