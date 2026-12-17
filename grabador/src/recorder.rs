use std::path::PathBuf;
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::*,
    window::Window,
};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub struct Config {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub mbps: u32,
    pub path: PathBuf,
}

#[derive(Clone, Copy)]
pub enum Source {
    Screen(Monitor),
    App(Window),
}

pub struct Recorder {
    encoder: Option<VideoEncoder>,
    interval: i64, // en unidades de 100 ns
    next: i64,
}

impl Recorder {
    pub fn push_audio(&mut self, pcm: &[u8]) {
        if let Some(encoder) = self.encoder.as_mut() {
            if let Err(e) = encoder.send_audio_buffer(pcm, 0) {
                eprintln!("audio: {e}");
            }
        }
    }
}

impl GraphicsCaptureApiHandler for Recorder {
    type Flags = Config;
    type Error = Error;

    fn new(ctx: Context<Config>) -> Result<Self, Error> {
        let c = ctx.flags;
        let encoder = VideoEncoder::new(
            VideoSettingsBuilder::new(c.width, c.height)
                .frame_rate(c.fps)
                .bitrate(c.mbps * 1_000_000),
            AudioSettingsBuilder::new(),
            ContainerSettingsBuilder::new(),
            &c.path,
        )?;
        Ok(Self { encoder: Some(encoder), interval: 10_000_000 / c.fps as i64, next: 0 })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, _: InternalCaptureControl) -> Result<(), Error> {
        // Descarta los cuadros que sobran para respetar los FPS elegidos
        let now = frame.timestamp()?.Duration;
        if now + self.interval / 4 < self.next {
            return Ok(());
        }
        self.next = (self.next + self.interval).max(now);
        if let Some(encoder) = self.encoder.as_mut() {
            encoder.send_frame(frame)?;
        }
        Ok(())
    }
}

pub type Session = CaptureControl<Recorder, Error>;

pub fn start(source: Source, config: Config) -> Result<Session, Error> {
    macro_rules! run {
        ($item:expr) => {
            Recorder::start_free_threaded(Settings::new(
                $item,
                CursorCaptureSettings::Default,
                DrawBorderSettings::Default,
                SecondaryWindowSettings::Default,
                MinimumUpdateIntervalSettings::Default,
                DirtyRegionSettings::Default,
                ColorFormat::Bgra8,
                config,
            ))
        };
    }
    Ok(match source {
        Source::Screen(m) => run!(m)?,
        Source::App(w) => run!(w)?,
    })
}

/// Detiene la captura y cierra el MP4 para que sea reproducible.
pub fn stop(session: Session) -> Result<(), Error> {
    let recorder = session.callback();
    let stopped = session.stop();
    let encoder = recorder.lock().encoder.take();
    if let Some(encoder) = encoder {
        encoder.finish()?;
    }
    stopped?;
    Ok(())
}
