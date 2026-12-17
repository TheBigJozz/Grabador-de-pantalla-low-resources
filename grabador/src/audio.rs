use crate::recorder::{Error, Recorder};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{collections::VecDeque, sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}, thread, time::{Duration, Instant}};

/// Volúmenes en porcentaje (0 = silenciado). Se pueden cambiar mientras se graba.
#[derive(Default)]
pub struct Levels {
    pub system: AtomicU32,
    pub mic: AtomicU32,
}

type Queue = Arc<parking_lot::Mutex<VecDeque<[f32; 2]>>>;

/// Abre un dispositivo y deja en la cola audio estéreo a 48 kHz.
/// Capturar desde un dispositivo de salida activa el "loopback" de Windows.
fn open(system: bool, queue: Queue) -> Result<cpal::Stream, Error> {
    let host = cpal::default_host();
    let device = if system { host.default_output_device() } else { host.default_input_device() }
        .ok_or("no se encontró el dispositivo")?;
    let supported = if system { device.default_output_config()? } else { device.default_input_config()? };
    let channels = supported.channels() as usize;
    let step = supported.sample_rate() as f64 / 48_000.0;
    let (mut pos, mut last) = (0.0_f64, [0.0_f32; 2]);
    let stream = device.build_input_stream(
        supported.config(),
        move |data: &[f32], _: &cpal::InputCallbackInfo| {
            let mut q = queue.lock();
            for f in data.chunks_exact(channels) {
                let now = [f[0], f[if channels > 1 { 1 } else { 0 }]];
                // Remuestreo lineal a 48 kHz
                while pos < 1.0 {
                    let t = pos as f32;
                    q.push_back([last[0] + (now[0] - last[0]) * t, last[1] + (now[1] - last[1]) * t]);
                    pos += step;
                }
                pos -= 1.0;
                last = now;
            }
            // Máximo medio segundo en cola, para que no se acumule retraso
            let extra = q.len().saturating_sub(24_000);
            q.drain(..extra);
        },
        |e| eprintln!("audio: {e}"),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

pub struct Mixer {
    running: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

impl Mixer {
    /// Devuelve el mezclador y un aviso si algún dispositivo no se pudo abrir.
    pub fn start(recorder: Arc<parking_lot::Mutex<Recorder>>, levels: Arc<Levels>) -> (Self, String) {
        let running = Arc::new(AtomicBool::new(true));
        let flag = running.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = thread::spawn(move || {
            let queues: [Queue; 2] = Default::default();
            let mut warning = String::new();
            // Los streams deben vivir en este hilo mientras se graba
            let mut streams = Vec::new();
            for (i, name) in ["sonido del sistema", "micrófono"].iter().enumerate() {
                match open(i == 0, queues[i].clone()) {
                    Ok(s) => streams.push(s),
                    Err(e) => warning += &format!("Sin {name}: {e}. "),
                }
            }
            let _ = tx.send(warning);
            let start = Instant::now();
            let mut sent = 0_u64;
            while flag.load(Relaxed) {
                thread::sleep(Duration::from_millis(10));
                // El reloj manda: si no suena nada, se rellena con silencio
                let due = (start.elapsed().as_millis() as u64).saturating_sub(60) * 48;
                let count = due.saturating_sub(sent) as usize;
                if count == 0 {
                    continue;
                }
                let mut mix = vec![[0.0_f32; 2]; count];
                for (queue, level) in queues.iter().zip([&levels.system, &levels.mic]) {
                    let gain = level.load(Relaxed) as f32 / 100.0;
                    let mut q = queue.lock();
                    for out in mix.iter_mut() {
                        let Some(s) = q.pop_front() else { break };
                        out[0] += s[0] * gain;
                        out[1] += s[1] * gain;
                    }
                }
                let bytes: Vec<u8> = mix.iter().flatten()
                    .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
                    .collect();
                recorder.lock().push_audio(&bytes);
                sent = due;
            }
        });
        let warning = rx.recv().unwrap_or_else(|_| "Falló el hilo de audio".into());
        (Self { running, thread }, warning)
    }

    pub fn stop(self) {
        self.running.store(false, Relaxed);
        let _ = self.thread.join();
    }
}
