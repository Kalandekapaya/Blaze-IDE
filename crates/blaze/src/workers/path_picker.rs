//! The native picker for files or a folder, run off the UI thread so the window keeps
//! drawing. (The project folder has its own, `folder_picker`.)

use std::path::PathBuf;
use std::thread;

use crossbeam_channel::Receiver;

/// What the picker lets you choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// One or more files.
    Files,
    /// One folder.
    Folder,
}

#[derive(Default)]
pub struct PathPicker {
    pending: Option<Receiver<Vec<PathBuf>>>,
}

impl PathPicker {
    /// Open the picker (does nothing if it's already open).
    pub fn open(&mut self, ctx: &egui::Context, pick: Pick, title: &str, start: Option<PathBuf>) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = ctx.clone();
        let title = title.to_owned();
        let spawned = thread::Builder::new()
            .name("blaze-path-picker".into())
            .spawn(move || {
                let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
                if let Some(dir) = start.filter(|d| d.is_dir()) {
                    dialog = dialog.set_directory(dir);
                }
                let picked: Vec<PathBuf> = match pick {
                    Pick::Files => pollster::block_on(dialog.pick_files())
                        .unwrap_or_default()
                        .iter()
                        .map(|h| h.path().to_path_buf())
                        .collect(),
                    Pick::Folder => pollster::block_on(dialog.pick_folder())
                        .iter()
                        .map(|h| h.path().to_path_buf())
                        .collect(),
                };
                let _ = tx.send(picked);
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.pending = Some(rx);
        }
    }

    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    /// What was picked, once the dialog has closed. Empty when it was cancelled.
    pub fn poll(&mut self) -> Option<Vec<PathBuf>> {
        let rx = self.pending.as_ref()?;
        match rx.try_recv() {
            Ok(picked) => {
                self.pending = None;
                Some(picked)
            }
            Err(crossbeam_channel::TryRecvError::Empty) => None,
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
        }
    }
}
