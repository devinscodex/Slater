//! OCR in the window: which pages are scans, the job that reads them on a worker
//! thread, the one-time model download, and the bottom strip and dialog that show it.
//!
//! Owns: the threads, their messages, and what the reader sees while they run.
//! Does not own: reading or writing PDFs (`slater-core::ocr`) or the models
//! themselves (`ocr_models`, `ocr_paddle`).
//!
//! Rules: nothing is downloaded without the reader saying yes in the dialog or on
//! the Settings page; the result is always a new file the reader chose; the window
//! never waits on a thread (it polls once a frame); Cancel stops after the page being read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Align, Layout, RichText};
use slater_core::{ocr, ocr_models, ocr_paddle::Paddle};

use crate::app::App;
use crate::{log, theme};

const CANCELLED: &str = "cancelled";

/// Which pages of a file have no text, found on a thread when the file opens.
pub enum Scans {
    Reading(Receiver<Vec<usize>>),
    Known(Vec<usize>),
}

impl Scans {
    /// Only PDFs can be OCR'd; for anything else the answer is "none" at once.
    pub fn start(path: &Path) -> Scans {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            return Scans::Known(Vec::new());
        }
        let (tx, rx) = channel();
        let p = path.to_path_buf();
        let spawned = std::thread::Builder::new().name("slater-scan".into()).spawn(move || {
            let _ = tx.send(ocr::pages_needing_ocr(&p).unwrap_or_default());
        });
        if spawned.is_err() {
            return Scans::Known(Vec::new());
        }
        Scans::Reading(rx)
    }

    /// Pick up the answer when it arrives. True the frame it does.
    pub fn poll(&mut self) -> bool {
        let Scans::Reading(rx) = self else { return false };
        match rx.try_recv() {
            Ok(v) => *self = Scans::Known(v),
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => *self = Scans::Known(Vec::new()),
        }
        true
    }

    /// Pages without text (empty while still reading).
    pub fn pages(&self) -> &[usize] {
        match self {
            Scans::Known(v) => v,
            Scans::Reading(_) => &[],
        }
    }
}

enum Msg {
    Stage(String),
    Total(usize),
    Page,
    Finished(Result<(), String>),
}

#[derive(PartialEq)]
enum Kind {
    Recognize,
    ModelsOnly,
}

struct Job {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    kind: Kind,
    stage: String,
    done: usize,
    total: usize,
    started: Instant,
    /// The file being written (recognize jobs).
    out: Option<PathBuf>,
}

/// A request waiting for the reader to agree to the download.
struct Waiting {
    src: PathBuf,
    out: PathBuf,
}

#[derive(Default)]
pub struct OcrState {
    job: Option<Job>,
    waiting: Option<Waiting>,
    /// Why the last model download failed, shown on the Settings page.
    pub models_error: Option<String>,
}

impl OcrState {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// True while the models are being fetched (for the Settings page).
    pub fn downloading(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.kind == Kind::ModelsOnly || j.stage.starts_with("Downloading"))
    }

    pub fn progress_text(&self) -> String {
        self.job.as_ref().map(|j| j.stage.clone()).unwrap_or_default()
    }
}

impl App {
    /// Whether the active file has pages OCR would read, and nothing else is running.
    pub(crate) fn can_ocr(&self) -> bool {
        !self.ocr.busy() && self.tabs.get(self.active).is_some_and(|t| !t.scans.pages().is_empty())
    }

    /// Ask where to save, then start (after a yes to the download, the first time).
    pub(crate) fn start_ocr(&mut self) {
        if !self.can_ocr() {
            return;
        }
        let src = self.tabs[self.active].path.clone();
        log::line(&format!("ocr requested for {}", src.display()));
        let Some(out) = self.ask_output(&src) else { return };
        if out == src {
            self.error = Some("Pick a different name: the original is never changed.".into());
            return;
        }
        let have = ocr_models::default_dir().is_some_and(|d| ocr_models::looks_present(&d));
        if have {
            self.spawn_ocr(Some((src, out)));
        } else {
            self.ocr.waiting = Some(Waiting { src, out });
        }
    }

    /// Where to write the result. `SLATER_OCR_OUT` answers without a dialog, for automated tests.
    fn ask_output(&self, src: &Path) -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("SLATER_OCR_OUT") {
            return Some(PathBuf::from(p));
        }
        let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut dlg = rfd::FileDialog::new().set_file_name(format!("{stem} (OCR).pdf")).add_filter("PDF", &["pdf"]);
        if let Some(dir) = src.parent() {
            dlg = dlg.set_directory(dir);
        }
        dlg.save_file()
    }

    /// Fetch the models only (the Settings page's button).
    pub(crate) fn download_models(&mut self) {
        if !self.ocr.busy() {
            self.spawn_ocr(None);
        }
    }

    /// Start the worker. `files` is the (source, output) to recognise, or None for the download alone.
    fn spawn_ocr(&mut self, files: Option<(PathBuf, PathBuf)>) {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let out = files.as_ref().map(|f| f.1.clone());
        let kind = if files.is_some() { Kind::Recognize } else { Kind::ModelsOnly };
        let t = tx.clone();
        let spawned = std::thread::Builder::new().name("slater-ocr".into()).spawn(move || {
            let r = work(files, &tx, &flag).map_err(|e| e.to_string());
            let _ = t.send(Msg::Finished(r));
        });
        match spawned {
            Ok(_) => {
                self.ocr.models_error = None;
                self.ocr.job = Some(Job { rx, cancel, kind, stage: "Starting".into(), done: 0, total: 0, started: Instant::now(), out });
            }
            Err(e) => self.error = Some(format!("Could not start text recognition: {e}")),
        }
    }

    /// Once a frame: read messages from the threads, then draw the dialog and strip.
    pub(crate) fn ocr_frame(&mut self, ui: &mut egui::Ui) {
        for t in &mut self.tabs {
            if t.scans.poll() {
                ui.ctx().request_repaint();
            }
        }
        self.ocr_poll(ui.ctx());
        self.ocr_dialog(ui.ctx());
        if self.ocr.job.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            egui::Panel::bottom("ocr").frame(egui::Frame::new().fill(theme::CANVAS).inner_margin(egui::Margin::symmetric(12, 6))).show(ui, |ui| self.ocr_strip(ui));
        }
    }

    fn ocr_poll(&mut self, ctx: &egui::Context) {
        let mut finished = None;
        if let Some(j) = &mut self.ocr.job {
            while let Ok(m) = j.rx.try_recv() {
                match m {
                    Msg::Stage(s) => j.stage = s,
                    Msg::Total(n) => (j.total, j.stage) = (n, "Reading pages".into()),
                    Msg::Page => j.done += 1,
                    Msg::Finished(r) => finished = Some(r),
                }
            }
        }
        let Some(result) = finished else { return };
        let job = self.ocr.job.take();
        let out = job.as_ref().and_then(|j| j.out.clone());
        let kind_models = job.as_ref().is_some_and(|j| j.kind == Kind::ModelsOnly);
        match result {
            Ok(()) => {
                log::line("ocr finished");
                if let Some(p) = out {
                    // The new file opens beside the original; its scans list starts again from the result.
                    self.open(p);
                }
            }
            Err(e) if e == CANCELLED => log::line("ocr cancelled"),
            Err(e) => {
                log::line(&format!("ocr failed: {e}"));
                if kind_models {
                    self.ocr.models_error = Some(e);
                } else {
                    self.error = Some(format!("Text recognition failed: {e}"));
                }
            }
        }
        ctx.request_repaint();
    }

    /// The question before the first download.
    fn ocr_dialog(&mut self, ctx: &egui::Context) {
        if self.ocr.waiting.is_none() {
            return;
        }
        let (mut yes, mut no) = (false, false);
        egui::Window::new("Download text-recognition models?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::window(&ctx.global_style()).fill(theme::MENU).inner_margin(18))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Reading scans needs 38 MB of models, downloaded once from huggingface.co and checked before use. They stay on this computer; no page is sent anywhere.").color(theme::SECONDARY));
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    yes = ui.add(egui::Button::new(RichText::new("Download and recognize").color(egui::Color32::from_rgb(0x04, 0x20, 0x1b))).fill(theme::primary())).clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
        if yes {
            if let Some(w) = self.ocr.waiting.take() {
                self.spawn_ocr(Some((w.src, w.out)));
            }
        } else if no || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.ocr.waiting = None;
        }
    }

    fn ocr_strip(&mut self, ui: &mut egui::Ui) {
        let Some(j) = &self.ocr.job else { return };
        let (text, frac) = if j.total > 0 {
            (format!("Reading page {} of {}", (j.done + 1).min(j.total), j.total), j.done as f32 / j.total as f32)
        } else {
            (j.stage.clone(), 0.0)
        };
        let left = (j.done > 0 && j.total > j.done).then(|| {
            let per = j.started.elapsed().as_secs_f32() / j.done as f32;
            format!("about {} s left", (per * (j.total - j.done) as f32).ceil() as u32)
        });
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.label(text);
            ui.add(egui::ProgressBar::new(frac).desired_width((ui.available_width() - 220.0).max(80.0)).animate(j.total == 0));
            if let Some(l) = left {
                ui.label(RichText::new(l).color(theme::MUTED));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| cancel = ui.button("Cancel").clicked());
        });
        if cancel {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// The thread's job: download what is missing, then (if asked) read the file.
fn work(files: Option<(PathBuf, PathBuf)>, tx: &Sender<Msg>, cancel: &AtomicBool) -> slater_core::Result<()> {
    let dir = ocr_models::default_dir().ok_or("no place to keep models: set SLATER_MODELS")?;
    ocr_models::ensure(&dir, &|m| {
        let _ = tx.send(Msg::Stage(m.to_string()));
    })?;
    let Some((src, out)) = files else { return Ok(()) };
    let _ = tx.send(Msg::Stage("Loading models".into()));
    let engine = Paddle::load(&dir)?;
    let _ = tx.send(Msg::Total(ocr::pages_needing_ocr(&src)?.len()));
    ocr::ocr_pdf(&src, &out, &|img| {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let words = engine.recognize(img)?;
        let _ = tx.send(Msg::Page);
        Ok(words)
    })?;
    Ok(())
}
