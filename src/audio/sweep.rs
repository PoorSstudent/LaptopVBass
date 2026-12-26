//! Real-time phase-continuous sine sweep calibration generator using native `winmm.dll`.
//! Synthesizes 48 kHz 16-bit PCM stereo with triple buffering (20 ms blocks),
//! smooth log-frequency interpolation, and 30 ms fade-in/fade-out envelopes.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

pub const SWEEP_SAMPLE_RATE: u32 = 48_000;
pub const SWEEP_CHANNELS: u16 = 2;
pub const SWEEP_BLOCK_FRAMES: usize = 960; // 20 ms at 48 kHz
pub const SWEEP_MIN_FREQ_HZ: f32 = 60.0;
pub const SWEEP_MAX_FREQ_HZ: f32 = 220.0;
pub const SWEEP_MIN_VOL_DB: f32 = -30.0;
pub const SWEEP_MAX_VOL_DB: f32 = -8.0;

const FADE_MS: f32 = 30.0;
const FREQ_SMOOTH_MS: f32 = 20.0;
const GAIN_SMOOTH_MS: f32 = 15.0;

/// Convert dBFS in `[-30, -8]` to linear amplitude.
#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    let clamped = db.clamp(SWEEP_MIN_VOL_DB, SWEEP_MAX_VOL_DB);
    10.0_f32.powf(clamped / 20.0)
}

/// Pure oscillator state for offline-testable block synthesis.
#[derive(Clone, Debug)]
pub struct SweepOscState {
    pub phase: f64,
    pub current_freq_hz: f32,
    pub current_gain: f32,
    pub env: f32,
    pub sample_rate: u32,
}

impl SweepOscState {
    pub fn new(start_freq_hz: f32, start_gain: f32, sample_rate: u32) -> Self {
        Self {
            phase: 0.0,
            current_freq_hz: start_freq_hz.clamp(SWEEP_MIN_FREQ_HZ, SWEEP_MAX_FREQ_HZ),
            current_gain: start_gain.clamp(0.0, 1.0),
            env: 0.0,
            sample_rate: sample_rate.max(8_000),
        }
    }
}

/// Render an interleaved stereo 16-bit PCM block with smooth per-sample log-frequency
/// interpolation and linear fade envelope. Strictly deterministic and side-effect free.
pub fn render_sweep_block(
    out_stereo: &mut [i16],
    state: &mut SweepOscState,
    target_freq_hz: f32,
    target_gain: f32,
    target_env: f32,
) {
    let sr = state.sample_rate as f64;
    let inv_sr = 1.0 / sr;
    let t_freq = target_freq_hz.clamp(SWEEP_MIN_FREQ_HZ, SWEEP_MAX_FREQ_HZ);
    let t_gain = target_gain.clamp(0.0, 1.0);
    let t_env = target_env.clamp(0.0, 1.0);

    let freq_alpha = (1.0 - (-1.0 / ((FREQ_SMOOTH_MS * 0.001) as f64 * sr)).exp()) as f32;
    let gain_alpha = (1.0 - (-1.0 / ((GAIN_SMOOTH_MS * 0.001) as f64 * sr)).exp()) as f32;
    let env_step = 1.0 / ((FADE_MS * 0.001) * state.sample_rate as f32).max(1.0);

    let target_log2 = t_freq.log2();
    let mut cur_log2 = state.current_freq_hz.max(20.0).log2();
    let mut cur_gain = state.current_gain;
    let mut env = state.env;
    let mut phase = state.phase;

    let frames = out_stereo.len() / 2;
    for i in 0..frames {
        cur_log2 += (target_log2 - cur_log2) * freq_alpha;
        let freq = cur_log2.exp2();

        cur_gain += (t_gain - cur_gain) * gain_alpha;

        if env < t_env {
            env = (env + env_step).min(t_env);
        } else if env > t_env {
            env = (env - env_step).max(t_env);
        }

        let sample_f = (phase * core::f64::consts::TAU).sin() as f32 * cur_gain * env;
        let pcm = (sample_f * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
        out_stereo[i * 2] = pcm;
        out_stereo[i * 2 + 1] = pcm;

        phase += freq as f64 * inv_sr;
        if phase >= 1.0 {
            phase -= phase.floor();
        }
    }

    state.phase = phase;
    state.current_freq_hz = cur_log2.exp2();
    state.current_gain = cur_gain;
    state.env = env;
}

struct SweepShared {
    freq_bits: AtomicU32,
    vol_db_bits: AtomicU32,
    stop_requested: AtomicBool,
    playing: AtomicBool,
}

pub struct SweepPlayer {
    shared: Arc<SweepShared>,
    thread: Option<JoinHandle<()>>,
}

impl Default for SweepPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl SweepPlayer {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SweepShared {
                freq_bits: AtomicU32::new(120.0_f32.to_bits()),
                vol_db_bits: AtomicU32::new((-18.0_f32).to_bits()),
                stop_requested: AtomicBool::new(false),
                playing: AtomicBool::new(false),
            }),
            thread: None,
        }
    }

    pub fn start(&mut self, freq_hz: f32, vol_db: f32) -> Result<(), String> {
        let freq = freq_hz.clamp(SWEEP_MIN_FREQ_HZ, SWEEP_MAX_FREQ_HZ);
        let db = vol_db.clamp(SWEEP_MIN_VOL_DB, SWEEP_MAX_VOL_DB);

        self.shared.freq_bits.store(freq.to_bits(), Ordering::Relaxed);
        self.shared.vol_db_bits.store(db.to_bits(), Ordering::Relaxed);

        if self.is_playing() {
            return Ok(());
        }

        // Clean up any finished previous handle.
        self.stop();

        #[cfg(windows)]
        {
            self.shared.stop_requested.store(false, Ordering::Release);
            let shared = Arc::clone(&self.shared);
            let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
            let handle = std::thread::Builder::new()
                .name("lvb-sweep".to_string())
                .spawn(move || {
                    win32_waveout::run_feeder_thread(shared, freq, db, tx);
                })
                .map_err(|e| format!("Failed to spawn sweep thread: {e}"))?;

            match rx.recv() {
                Ok(Ok(())) => {
                    self.thread = Some(handle);
                    Ok(())
                }
                Ok(Err(e)) => {
                    let _ = handle.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = handle.join();
                    Err("Sweep thread terminated before initializing waveOut".to_string())
                }
            }
        }

        #[cfg(not(windows))]
        {
            Err("winmm waveOut sweep is only supported on Windows".to_string())
        }
    }

    pub fn set_frequency(&self, freq_hz: f32) {
        let freq = freq_hz.clamp(SWEEP_MIN_FREQ_HZ, SWEEP_MAX_FREQ_HZ);
        self.shared.freq_bits.store(freq.to_bits(), Ordering::Relaxed);
    }

    pub fn set_volume_db(&self, vol_db: f32) {
        let db = vol_db.clamp(SWEEP_MIN_VOL_DB, SWEEP_MAX_VOL_DB);
        self.shared.vol_db_bits.store(db.to_bits(), Ordering::Relaxed);
    }

    pub fn stop(&mut self) {
        self.shared.stop_requested.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.shared.playing.store(false, Ordering::Release);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
    }
}

impl Drop for SweepPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod win32_waveout {
    use super::*;
    use core::ptr::{null, null_mut};
    use std::sync::mpsc::Sender;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Media::Audio::{
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
        waveOutWrite, CALLBACK_EVENT, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM,
        WAVE_MAPPER, WHDR_DONE,
    };
    use windows_sys::Win32::Media::MMSYSERR_NOERROR;
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    const NUM_BUFFERS: usize = 3;

    struct EventGuard(HANDLE);
    impl Drop for EventGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    struct WaveSessionGuard {
        hwo: HWAVEOUT,
        headers: Vec<Box<WAVEHDR>>,
        _buffers: Vec<Vec<i16>>,
        prepared_count: usize,
        hdr_size: u32,
    }

    impl Drop for WaveSessionGuard {
        fn drop(&mut self) {
            if !self.hwo.is_null() {
                unsafe {
                    waveOutReset(self.hwo);
                    for i in 0..self.prepared_count {
                        waveOutUnprepareHeader(self.hwo, self.headers[i].as_mut(), self.hdr_size);
                    }
                    waveOutClose(self.hwo);
                }
            }
            // `_buffers` and `headers` drop only after `waveOutClose` completes.
        }
    }

    fn open_wave_out_with_fallback(event: HANDLE) -> Result<(HWAVEOUT, u32), String> {
        let block_align = SWEEP_CHANNELS * 2;
        let mut last_err = 0u32;
        for sr in [SWEEP_SAMPLE_RATE, 44_100] {
            let fmt = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: SWEEP_CHANNELS,
                nSamplesPerSec: sr,
                nAvgBytesPerSec: sr * block_align as u32,
                nBlockAlign: block_align,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut hwo: HWAVEOUT = null_mut();
            let res = unsafe {
                waveOutOpen(
                    &mut hwo,
                    WAVE_MAPPER,
                    &fmt,
                    event as usize,
                    0,
                    CALLBACK_EVENT,
                )
            };
            if res == MMSYSERR_NOERROR && !hwo.is_null() {
                return Ok((hwo, sr));
            }
            last_err = res;
        }
        Err(format!("waveOutOpen failed (MMRESULT {last_err})"))
    }

    pub fn run_feeder_thread(
        shared: Arc<SweepShared>,
        start_freq: f32,
        start_db: f32,
        ready_tx: Sender<Result<(), String>>,
    ) {
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            let _ = ready_tx.send(Err("CreateEventW failed".to_string()));
            return;
        }
        let _event_guard = EventGuard(event);

        let (hwo, actual_sr) = match open_wave_out_with_fallback(event) {
            Ok(v) => v,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        let block_frames = (actual_sr as usize / 50).max(256); // 20 ms blocks
        let mut buffers: Vec<Vec<i16>> = (0..NUM_BUFFERS)
            .map(|_| vec![0i16; block_frames * SWEEP_CHANNELS as usize])
            .collect();
        let headers: Vec<Box<WAVEHDR>> = buffers
            .iter_mut()
            .map(|buf| {
                let bytes = (buf.len() * core::mem::size_of::<i16>()) as u32;
                Box::new(WAVEHDR {
                    lpData: buf.as_mut_ptr().cast(),
                    dwBufferLength: bytes,
                    dwBytesRecorded: 0,
                    dwUser: 0,
                    dwFlags: 0,
                    dwLoops: 0,
                    lpNext: null_mut(),
                    reserved: 0,
                })
            })
            .collect();

        let hdr_size = core::mem::size_of::<WAVEHDR>() as u32;
        let mut session = WaveSessionGuard {
            hwo,
            headers,
            _buffers: buffers,
            prepared_count: 0,
            hdr_size,
        };

        for i in 0..NUM_BUFFERS {
            let st = unsafe {
                waveOutPrepareHeader(session.hwo, session.headers[i].as_mut(), session.hdr_size)
            };
            if st != MMSYSERR_NOERROR {
                let _ = ready_tx.send(Err(format!("waveOutPrepareHeader failed ({st})")));
                return;
            }
            session.prepared_count += 1;
        }

        let mut osc = SweepOscState::new(start_freq, db_to_linear(start_db), actual_sr);

        // Prime all 3 buffers before signaling ready.
        for i in 0..NUM_BUFFERS {
            let freq = f32::from_bits(shared.freq_bits.load(Ordering::Relaxed));
            let gain = db_to_linear(f32::from_bits(shared.vol_db_bits.load(Ordering::Relaxed)));
            render_sweep_block(&mut session._buffers[i], &mut osc, freq, gain, 1.0);
            let st = unsafe {
                waveOutWrite(session.hwo, session.headers[i].as_mut(), session.hdr_size)
            };
            if st != MMSYSERR_NOERROR {
                let _ = ready_tx.send(Err(format!("waveOutWrite failed ({st})")));
                return;
            }
        }

        shared.playing.store(true, Ordering::Release);
        let _ = ready_tx.send(Ok(()));

        let mut fading_out = false;
        let mut tail_blocks_left = 0usize;
        let mut device_error = false;

        while !(fading_out && tail_blocks_left == 0) && !device_error {
            unsafe {
                WaitForSingleObject(event, 15);
            }

            let stop_req = shared.stop_requested.load(Ordering::Acquire);
            if stop_req && !fading_out {
                fading_out = true;
                // 3 blocks (~60 ms) guarantees complete 30 ms fade-out + quiet tail block.
                tail_blocks_left = NUM_BUFFERS;
            }

            for i in 0..NUM_BUFFERS {
                let flags = unsafe {
                    core::ptr::read_unaligned(core::ptr::addr_of!(session.headers[i].dwFlags))
                };
                if (flags & WHDR_DONE) == 0 {
                    continue;
                }
                let target_env = if fading_out { 0.0 } else { 1.0 };
                if fading_out {
                    if tail_blocks_left == 0 {
                        continue;
                    }
                    tail_blocks_left -= 1;
                }
                let freq = f32::from_bits(shared.freq_bits.load(Ordering::Relaxed));
                let gain =
                    db_to_linear(f32::from_bits(shared.vol_db_bits.load(Ordering::Relaxed)));
                render_sweep_block(&mut session._buffers[i], &mut osc, freq, gain, target_env);
                let st = unsafe {
                    waveOutWrite(session.hwo, session.headers[i].as_mut(), session.hdr_size)
                };
                if st != MMSYSERR_NOERROR {
                    device_error = true;
                    break;
                }
            }
        }

        // Wait briefly for all queued fade-out buffers to finish before reset/close.
        if !device_error {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(90);
            while std::time::Instant::now() < deadline {
                let all_done = session.headers.iter().all(|h| {
                    (unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(h.dwFlags)) }
                        & WHDR_DONE)
                        != 0
                });
                if all_done {
                    break;
                }
                unsafe {
                    WaitForSingleObject(event, 15);
                }
            }
        }
        shared.playing.store(false, Ordering::Release);
        // `session` drops here in guaranteed safe order: Reset -> Unprepare -> Close -> buffers.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_math_is_phase_continuous_and_fades_smoothly() {
        let mut state = SweepOscState::new(180.0, db_to_linear(-18.0), SWEEP_SAMPLE_RATE);
        let mut block = vec![0i16; SWEEP_BLOCK_FRAMES * 2];

        // Block 1: fade in at 180 Hz -> starts at 0.
        render_sweep_block(&mut block, &mut state, 180.0, db_to_linear(-18.0), 1.0);
        assert!(block[0].abs() < 20, "must fade in from silence");
        assert!(state.env > 0.6, "env should progress through 30ms fade-in");

        // Block 2: finish fade in and glide toward 80 Hz -> check no step discontinuities.
        let last_prev = block[block.len() - 2] as i32;
        render_sweep_block(&mut block, &mut state, 80.0, db_to_linear(-18.0), 1.0);
        let first_next = block[0] as i32;
        let boundary_jump = (first_next - last_prev).abs();
        assert!(
            boundary_jump < 400,
            "phase discontinuity across block boundary: {boundary_jump}"
        );
        let mut max_step = 0i32;
        let mut max_amp = 0i32;
        for f in 1..SWEEP_BLOCK_FRAMES {
            let s0 = block[(f - 1) * 2] as i32;
            let s1 = block[f * 2] as i32;
            max_step = max_step.max((s1 - s0).abs());
            max_amp = max_amp.max(s1.abs());
        }
        assert!(max_step < 400, "unexpected sample jump: {max_step}");
        let expected_amp = (db_to_linear(-18.0) * 32767.0) as i32;
        assert!(
            (max_amp - expected_amp).abs() < 150,
            "amplitude {max_amp} should match -18 dBFS ({expected_amp})"
        );
        assert!(state.current_freq_hz < 180.0 && state.current_freq_hz > 80.0);

        // Blocks 3 & 4: fade out to silence cleanly.
        render_sweep_block(&mut block, &mut state, 80.0, db_to_linear(-18.0), 0.0);
        render_sweep_block(&mut block, &mut state, 80.0, db_to_linear(-18.0), 0.0);
        assert_eq!(state.env, 0.0);
        assert_eq!(block[block.len() - 1], 0);
        assert_eq!(block[block.len() - 2], 0);
    }

    #[test]
    fn db_to_linear_clamps_range() {
        assert!((db_to_linear(-30.0) - db_to_linear(-60.0)).abs() < 1e-6);
        assert!((db_to_linear(-8.0) - db_to_linear(0.0)).abs() < 1e-6);
        assert!(db_to_linear(-18.0) > 0.12 && db_to_linear(-18.0) < 0.13);
    }
}
