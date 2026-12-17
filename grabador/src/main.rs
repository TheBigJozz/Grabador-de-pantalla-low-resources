#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod recorder;

use audio::{Levels, Mixer};
use eframe::egui;
use std::sync::{Arc, atomic::Ordering::Relaxed};
use recorder::{Config, Session, Source};
use std::{path::PathBuf, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use windows_capture::{monitor::Monitor, window::Window};

const TITLE: &str = "Grabador";
const PROFILES: [(&str, u32, u32); 3] =
    [("Ligero", 30, 4), ("Equilibrado", 30, 8), ("Alta", 60, 14)];

struct App {
    sources: Vec<(String, Source)>,
    selected: usize,
    fps: u32,
    mbps: u32,
    session: Option<(Session, Instant)>,
    mixer: Option<Mixer>,
    levels: Arc<Levels>,
    status: String,
}

fn sources() -> Vec<(String, Source)> {
    let mut list = Vec::new();
    for (i, m) in Monitor::enumerate().unwrap_or_default().into_iter().enumerate() {
        list.push((format!("Pantalla {}", i + 1), Source::Screen(m)));
    }
    for w in Window::enumerate().unwrap_or_default() {
        match w.title() {
            Ok(t) if !t.is_empty() && t != TITLE => list.push((t, Source::App(w))),
            _ => {}
        }
    }
    list
}

fn output_path() -> std::io::Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    let dir = home.join("Videos").join(TITLE);
    std::fs::create_dir_all(&dir)?;
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    Ok(dir.join(format!("grabacion_{secs}.mp4")))
}

impl App {
    fn start(&mut self) -> Result<(), recorder::Error> {
        let source = self.sources.get(self.selected).ok_or("Nada que grabar")?.1;
        let (w, h) = match source {
            Source::Screen(m) => (m.width()?, m.height()?),
            Source::App(w) => (w.width()?.max(0) as u32, w.height()?.max(0) as u32),
        };
        if w < 64 || h < 64 {
            return Err("La ventana es muy pequeña o está minimizada".into());
        }
        let path = output_path()?;
        self.status = format!("Guardando en {}", path.display());
        // H.264 necesita medidas pares
        let config = Config { width: w & !1, height: h & !1, fps: self.fps, mbps: self.mbps, path };
        let session = recorder::start(source, config)?;
        let (mixer, warning) = Mixer::start(session.callback(), self.levels.clone());
        if !warning.is_empty() {
            self.status = warning;
        }
        self.mixer = Some(mixer);
        self.session = Some((session, Instant::now()));
        Ok(())
    }

    fn stop(&mut self) {
        // Primero el audio, después se cierra el archivo
        if let Some(mixer) = self.mixer.take() {
            mixer.stop();
        }
        if let Some((session, _)) = self.session.take() {
            if let Err(e) = recorder::stop(session) {
                self.status = format!("Error al guardar: {e}");
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        // Si la ventana grabada se cierra o la captura falla, cerrar el archivo
        if self.session.as_ref().is_some_and(|(s, _)| s.is_finished()) {
            self.stop();
        }
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.add_enabled_ui(self.session.is_none(), |ui| {
                let current = self.sources.get(self.selected).map_or("-", |s| s.0.as_str());
                egui::ComboBox::from_label("Fuente")
                    .width(240.0)
                    .truncate()
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in self.sources.iter().enumerate() {
                            ui.selectable_value(&mut self.selected, i, name.as_str());
                        }
                    });
                if ui.button("Actualizar lista").clicked() {
                    self.sources = sources();
                    self.selected = 0;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    for (name, fps, mbps) in PROFILES {
                        let active = self.fps == fps && self.mbps == mbps;
                        if ui.selectable_label(active, name).clicked() {
                            (self.fps, self.mbps) = (fps, mbps);
                        }
                    }
                });
                ui.add(egui::Slider::new(&mut self.fps, 15..=60).text("FPS"));
                ui.add(egui::Slider::new(&mut self.mbps, 2..=40).text("Mbps"));
            });
            ui.separator();
            ui.label("Mezclador");
            for (name, level) in [("🔊 Sistema", &self.levels.system), ("🎤 Micrófono", &self.levels.mic)] {
                let mut value = level.load(Relaxed);
                let mut on = value > 0;
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut on, name).changed() {
                        value = if on { 100 } else { 0 };
                    }
                    ui.add(egui::Slider::new(&mut value, 0..=200).suffix("%"));
                });
                level.store(value, Relaxed);
            }
            ui.separator();
            if let Some((_, since)) = &self.session {
                let s = since.elapsed().as_secs();
                if ui.button(format!("■ Detener  {:02}:{:02}", s / 60, s % 60)).clicked() {
                    self.stop();
                }
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            } else if ui.button("● Grabar").clicked() {
                if let Err(e) = self.start() {
                    self.status = format!("Error: {e}");
                }
            }
            ui.label(&self.status);
        });
    }

    // Al cerrar la ventana no se pierde la grabación
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.stop();
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([380.0, 340.0]),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        Ok(Box::new(App {
            sources: sources(),
            selected: 0,
            fps: 30,
            mbps: 8,
            session: None,
            mixer: None,
            levels: Arc::new(Levels { system: 100.into(), mic: 100.into() }),
            status: String::new(),
        }))
    }))
}
