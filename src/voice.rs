use crate::config::app_data_dir;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Media::Audio::{
    waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart,
    waveInStop, waveInUnprepareHeader, CALLBACK_EVENT, HWAVEIN, WAVEFORMATEX, WAVEHDR,
    WAVE_FORMAT_PCM, WAVE_MAPPER,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[cfg(target_os = "windows")]
pub const WM_VOICE_WAKE: u32 = 0x8000 + 4; // WM_APP + 4
#[cfg(target_os = "windows")]
pub const WM_VOICE_ENROLL_PROGRESS: u32 = 0x8000 + 5; // WM_APP + 5

#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, Copy)]
pub enum VoiceNotify {
    Wake,
    EnrollStep(usize),
}

const SAMPLE_RATE: u32 = 16_000;
const CHUNK_SAMPLES: usize = 800; // 50 ms at 16 kHz
const NUM_BANDS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VoiceProfile {
    pub templates: Vec<Vec<Vec<f32>>>,
    #[serde(default)]
    pub speaker_vecs: Vec<Vec<f32>>,
}

pub fn voice_profile_path() -> PathBuf {
    app_data_dir().join("voice_profile.json")
}

impl VoiceProfile {
    pub fn load() -> Option<Self> {
        let path = voice_profile_path();
        let data = fs::read_to_string(path).ok()?;
        let prof: Self = serde_json::from_str(&data).ok()?;
        if prof.templates.is_empty() {
            None
        } else {
            Some(prof)
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = app_data_dir();
        fs::create_dir_all(&dir)?;
        let json = serde_json::to_string(self)?;
        fs::write(voice_profile_path(), json)
    }

    pub fn delete() {
        let _ = fs::remove_file(voice_profile_path());
    }
}

pub fn has_voice_profile() -> bool {
    VoiceProfile::load().is_some()
}

fn rms_energy(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples
        .iter()
        .map(|&s| {
            let v = (s as f64) / 32768.0;
            v * v
        })
        .sum();
    (sum / (samples.len() as f64)).sqrt() as f32
}

fn sensitivity_rms_threshold(sens: u8) -> f32 {
    match sens {
        0 => 0.014, // Yakın / Sıkı
        2 => 0.004, // Geniş / Hassas
        _ => 0.008, // Orta
    }
}

/// Extracts `(word_frames, speaker_timbre_vec)`:
/// - `word_frames`: CMS-normalized 16-band log-spectral frames (captures the word "Memo").
/// - `speaker_timbre_vec`: L2-normalized raw spectral envelope (captures the speaker's vocal formants/timbre).
pub fn extract_features_with_speaker(samples: &[i16]) -> (Vec<Vec<f32>>, Vec<f32>) {
    if samples.len() < 800 {
        return (Vec::new(), Vec::new());
    }
    // Pre-emphasis
    let mut pre = Vec::with_capacity(samples.len());
    let mut prev = 0.0f32;
    for &s in samples {
        let x = (s as f32) / 32768.0;
        pre.push(x - 0.97 * prev);
        prev = x;
    }

    // 16 logarithmically spaced center frequencies from 160 Hz to 4400 Hz
    let band_freqs: Vec<f32> = (0..NUM_BANDS)
        .map(|i| {
            let t = (i as f32) / ((NUM_BANDS - 1) as f32);
            160.0 * (4400.0f32 / 160.0).powf(t)
        })
        .collect();

    let win_len = 400usize; // 25 ms
    let hop_len = 200usize; // 12.5 ms
    let hann: Vec<f32> = (0..win_len)
        .map(|n| 0.5 * (1.0 - (2.0 * PI * (n as f32) / ((win_len - 1) as f32)).cos()))
        .collect();

    let coeffs: Vec<f32> = band_freqs
        .iter()
        .map(|&f| {
            let k = (0.5 + (win_len as f32) * f / (SAMPLE_RATE as f32)).floor();
            let omega = (2.0 * PI * k) / (win_len as f32);
            2.0 * omega.cos()
        })
        .collect();

    let mut frames: Vec<Vec<f32>> = Vec::new();
    let mut pos = 0usize;
    while pos + win_len <= pre.len() {
        let slice = &pre[pos..pos + win_len];
        let mut feat = Vec::with_capacity(NUM_BANDS);
        for &coeff in &coeffs {
            let mut s1 = 0.0f32;
            let mut s2 = 0.0f32;
            for (i, &x) in slice.iter().enumerate() {
                let s0 = x * hann[i] + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(1e-8);
            feat.push(power.ln());
        }
        frames.push(feat);
        pos += hop_len;
    }

    if frames.len() < 6 {
        return (Vec::new(), Vec::new());
    }

    // Raw spectral mean = speaker timbre / formant signature (zero-meaned across bands to remove volume)
    let mut mean = vec![0.0f32; NUM_BANDS];
    for f in &frames {
        for (i, &v) in f.iter().enumerate() {
            mean[i] += v;
        }
    }
    let nf = frames.len() as f32;
    for m in &mut mean {
        *m /= nf;
    }

    let band_avg = mean.iter().sum::<f32>() / (NUM_BANDS as f32);
    let mut speaker_vec: Vec<f32> = mean.iter().map(|&m| m - band_avg).collect();
    let spk_norm = speaker_vec.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    for v in &mut speaker_vec {
        *v /= spk_norm;
    }

    // Cepstral / Spectral Mean Subtraction for word shape
    for f in &mut frames {
        let mut norm_sq = 0.0f32;
        for (i, v) in f.iter_mut().enumerate() {
            *v -= mean[i];
            norm_sq += *v * *v;
        }
        let norm = norm_sq.sqrt().max(1e-6);
        for v in f.iter_mut() {
            *v /= norm;
        }
    }

    (frames, speaker_vec)
}

#[allow(dead_code)]
pub fn extract_features(samples: &[i16]) -> Vec<Vec<f32>> {
    extract_features_with_speaker(samples).0
}

pub fn dtw_cosine_distance(a: &[Vec<f32>], b: &[Vec<f32>]) -> f32 {
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        return 1.0;
    }
    if (n as f32) > (m as f32) * 2.2 || (m as f32) > (n as f32) * 2.2 {
        return 1.0;
    }
    let inf = 1e9f32;
    let mut dp = vec![vec![inf; m + 1]; n + 1];
    dp[0][0] = 0.0;
    let band = (n.max(m) / 2).max(4);

    for i in 1..=n {
        let j_start = i.saturating_sub(band).max(1);
        let j_end = (i + band).min(m);
        for j in j_start..=j_end {
            let dot: f32 = a[i - 1]
                .iter()
                .zip(b[j - 1].iter())
                .map(|(x, y)| x * y)
                .sum();
            let cost = (1.0 - dot).clamp(0.0, 2.0);
            let best_prev = dp[i - 1][j].min(dp[i][j - 1]).min(dp[i - 1][j - 1]);
            dp[i][j] = cost + best_prev;
        }
    }
    dp[n][m] / ((n + m) as f32 * 0.5)
}

pub fn speaker_cosine_distance(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    (1.0 - dot).clamp(0.0, 2.0)
}

pub fn match_profile(
    profile: &VoiceProfile,
    candidate_frames: &[Vec<f32>],
    candidate_speaker: &[f32],
    sens: u8,
) -> bool {
    if candidate_frames.is_empty() || profile.templates.is_empty() {
        return false;
    }

    // Auto-calibrate word DTW threshold from the user's own enrolled templates
    let mut intra_dtw_max = 0.29f32;
    for i in 0..profile.templates.len() {
        for j in (i + 1)..profile.templates.len() {
            let d = dtw_cosine_distance(&profile.templates[i], &profile.templates[j]);
            if d < 0.65 && d > intra_dtw_max {
                intra_dtw_max = d;
            }
        }
    }
    let dtw_mult = match sens {
        0 => 1.08,
        2 => 1.36,
        _ => 1.22,
    };
    let dtw_thresh = (intra_dtw_max * dtw_mult).clamp(0.28, 0.46);

    let best_dtw = profile
        .templates
        .iter()
        .map(|t| dtw_cosine_distance(t, candidate_frames))
        .fold(f32::MAX, f32::min);
    if best_dtw > dtw_thresh {
        return false;
    }

    // Auto-calibrate speaker timbre sphere around the user's vocal centroid
    // Note: for N=3 samples, out-of-sample (1 - cos) is ~2x in-sample (1 - cos) to centroid.
    if !profile.speaker_vecs.is_empty() && !candidate_speaker.is_empty() {
        let dim = candidate_speaker.len();
        let valid_vecs: Vec<&Vec<f32>> = profile
            .speaker_vecs
            .iter()
            .filter(|v| v.len() == dim)
            .collect();
        if !valid_vecs.is_empty() {
            let mut centroid = vec![0.0f32; dim];
            for v in &valid_vecs {
                for (k, &val) in v.iter().enumerate() {
                    centroid[k] += val;
                }
            }
            let c_norm = centroid.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            for c in &mut centroid {
                *c /= c_norm;
            }

            let mut max_radius = 0.11f32;
            for v in &valid_vecs {
                let r = speaker_cosine_distance(v, &centroid);
                if r > max_radius {
                    max_radius = r;
                }
            }
            let spk_mult = match sens {
                0 => 2.15, // Sıkı: kendi ses küren
                2 => 3.10, // Geniş
                _ => 2.55, // Orta: kendi ses varyasyonunu kapsar, başkasını eler
            };
            let allowed_radius = (max_radius * spk_mult).clamp(0.22, 0.42);
            let cand_radius = speaker_cosine_distance(candidate_speaker, &centroid);
            if cand_radius > allowed_radius {
                return false;
            }
        }
    }
    true
}

#[cfg(target_os = "windows")]
struct AudioCapture {
    hwi: HWAVEIN,
    event: HANDLE,
    buffers: [Vec<i16>; 2],
    headers: [Box<WAVEHDR>; 2],
}

#[cfg(target_os = "windows")]
impl AudioCapture {
    fn open() -> Option<Self> {
        unsafe {
            let ev = CreateEventW(None, false, false, None).ok()?;
            let wfx = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut hwi = HWAVEIN::default();
            let res = waveInOpen(
                Some(&mut hwi),
                WAVE_MAPPER,
                &wfx,
                ev.0 as usize,
                0,
                CALLBACK_EVENT,
            );
            if res != 0 {
                let _ = CloseHandle(ev);
                return None;
            }

            let mut bufs = [vec![0i16; CHUNK_SAMPLES], vec![0i16; CHUNK_SAMPLES]];
            let mut hdrs = [
                Box::new(WAVEHDR {
                    lpData: windows::core::PSTR(bufs[0].as_mut_ptr() as *mut u8),
                    dwBufferLength: (CHUNK_SAMPLES * 2) as u32,
                    ..Default::default()
                }),
                Box::new(WAVEHDR {
                    lpData: windows::core::PSTR(bufs[1].as_mut_ptr() as *mut u8),
                    dwBufferLength: (CHUNK_SAMPLES * 2) as u32,
                    ..Default::default()
                }),
            ];

            for h in &mut hdrs {
                waveInPrepareHeader(hwi, h.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
                waveInAddBuffer(hwi, h.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            waveInStart(hwi);

            Some(Self {
                hwi,
                event: ev,
                buffers: bufs,
                headers: hdrs,
            })
        }
    }

    fn next_chunk(&mut self, stop: &AtomicBool) -> Option<Vec<i16>> {
        unsafe {
            while !stop.load(Ordering::Relaxed) {
                for idx in 0..2 {
                    if (self.headers[idx].dwFlags & 1) != 0 {
                        let count = (self.headers[idx].dwBytesRecorded as usize) / 2;
                        let out = if count > 0 {
                            Some(self.buffers[idx][..count].to_vec())
                        } else {
                            None
                        };
                        self.headers[idx].dwFlags &= !1;
                        waveInAddBuffer(
                            self.hwi,
                            self.headers[idx].as_mut(),
                            std::mem::size_of::<WAVEHDR>() as u32,
                        );
                        if let Some(samples) = out {
                            return Some(samples);
                        }
                    }
                }
                let _ = WaitForSingleObject(self.event, 100);
            }
            None
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for AudioCapture {
    fn drop(&mut self) {
        unsafe {
            waveInStop(self.hwi);
            waveInReset(self.hwi);
            for h in &mut self.headers {
                waveInUnprepareHeader(self.hwi, h.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            waveInClose(self.hwi);
            let _ = CloseHandle(self.event);
        }
    }
}

#[cfg(not(target_os = "windows"))]
struct AudioCapture {
    _stream: cpal::Stream,
    rx: std::sync::mpsc::Receiver<Vec<i16>>,
}

#[cfg(not(target_os = "windows"))]
impl AudioCapture {
    fn open() -> Option<Self> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host.default_input_device()?;
        let supported = device.default_input_config().ok()?;
        let in_rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let config: cpal::StreamConfig = supported.clone().into();
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<i16>>(64);

        let ratio = (in_rate as f32) / (SAMPLE_RATE as f32);
        let mut accum_pos = 0.0f32;
        let mut pending: Vec<i16> = Vec::with_capacity(CHUNK_SAMPLES);

        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_input_stream(
                    &config,
                    move |data: &[f32], _| {
                        let frames = data.len() / channels.max(1);
                        let mut i = accum_pos;
                        while (i as usize) < frames {
                            let idx = (i as usize) * channels;
                            let mut sum = 0.0f32;
                            for c in 0..channels {
                                sum += data[idx + c];
                            }
                            let mono = (sum / (channels as f32)).clamp(-1.0, 1.0);
                            pending.push((mono * 32767.0) as i16);
                            if pending.len() >= CHUNK_SAMPLES {
                                let _ = tx.try_send(std::mem::take(&mut pending));
                            }
                            i += ratio;
                        }
                        accum_pos = i - (frames as f32);
                    },
                    |_| {},
                    None,
                )
                .ok()?,
            cpal::SampleFormat::I16 => device
                .build_input_stream(
                    &config,
                    move |data: &[i16], _| {
                        let frames = data.len() / channels.max(1);
                        let mut i = accum_pos;
                        while (i as usize) < frames {
                            let idx = (i as usize) * channels;
                            let mut sum = 0i32;
                            for c in 0..channels {
                                sum += data[idx + c] as i32;
                            }
                            pending.push((sum / (channels as i32)) as i16);
                            if pending.len() >= CHUNK_SAMPLES {
                                let _ = tx.try_send(std::mem::take(&mut pending));
                            }
                            i += ratio;
                        }
                        accum_pos = i - (frames as f32);
                    },
                    |_| {},
                    None,
                )
                .ok()?,
            _ => return None,
        };
        stream.play().ok()?;
        Some(Self { _stream: stream, rx })
    }

    fn next_chunk(&mut self, stop: &AtomicBool) -> Option<Vec<i16>> {
        while !stop.load(Ordering::Relaxed) {
            match self.rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(chunk) => return Some(chunk),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
        None
    }
}

fn capture_one_utterance(
    cap: &mut AudioCapture,
    stop: &AtomicBool,
    rms_thresh: f32,
) -> Option<Vec<i16>> {
    let mut speaking = false;
    let mut active_hits = 0usize;
    let mut silence_hits = 0usize;
    let mut pre_roll: Vec<i16> = Vec::new();
    let mut utterance: Vec<i16> = Vec::new();

    while let Some(chunk) = cap.next_chunk(stop) {
        let rms = rms_energy(&chunk);
        if !speaking {
            if rms >= rms_thresh {
                active_hits += 1;
                if active_hits == 1 {
                    utterance.clear();
                    utterance.extend_from_slice(&pre_roll);
                }
                utterance.extend_from_slice(&chunk);
                if active_hits >= 2 {
                    speaking = true;
                    silence_hits = 0;
                }
            } else {
                active_hits = 0;
                pre_roll = chunk;
            }
        } else {
            utterance.extend_from_slice(&chunk);
            if rms < rms_thresh * 0.65 {
                silence_hits += 1;
            } else {
                silence_hits = 0;
            }
            if silence_hits >= 4 || utterance.len() >= (SAMPLE_RATE as usize) * 13 / 10 {
                if utterance.len() >= 3200 {
                    return Some(utterance);
                }
                speaking = false;
                active_hits = 0;
                utterance.clear();
            }
        }
    }
    None
}

struct VoiceController {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    sensitivity: Arc<AtomicU8>,
}

static CONTROLLER: OnceLock<Mutex<Option<VoiceController>>> = OnceLock::new();

fn ctrl_lock() -> &'static Mutex<Option<VoiceController>> {
    CONTROLLER.get_or_init(|| Mutex::new(None))
}

pub fn stop_voice_listener() {
    if let Ok(mut guard) = ctrl_lock().lock() {
        if let Some(mut c) = guard.take() {
            c.stop.store(true, Ordering::SeqCst);
            if let Some(h) = c.handle.take() {
                let _ = h.join();
            }
        }
    }
}

pub fn set_voice_sensitivity(sens: u8) {
    if let Ok(guard) = ctrl_lock().lock() {
        if let Some(ref c) = *guard {
            c.sensitivity.store(sens, Ordering::Relaxed);
        }
    }
}

fn spawn_listener_with<F>(sens: u8, notify: F)
where
    F: Fn() + Send + 'static,
{
    stop_voice_listener();
    let Some(profile) = VoiceProfile::load() else {
        return;
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cl = stop.clone();
    let sens_arc = Arc::new(AtomicU8::new(sens));
    let sens_cl = sens_arc.clone();

    let handle = thread::spawn(move || {
        let Some(mut cap) = AudioCapture::open() else {
            return;
        };
        let mut last_wake = std::time::Instant::now() - std::time::Duration::from_secs(10);
        while !stop_cl.load(Ordering::Relaxed) {
            let s = sens_cl.load(Ordering::Relaxed);
            let thresh = sensitivity_rms_threshold(s);
            let Some(utt) = capture_one_utterance(&mut cap, &stop_cl, thresh) else {
                break;
            };
            if last_wake.elapsed() < std::time::Duration::from_secs(2) {
                continue;
            }
            let (feats, spk_vec) = extract_features_with_speaker(&utt);
            if match_profile(&profile, &feats, &spk_vec, s) {
                last_wake = std::time::Instant::now();
                notify();
            }
        }
    });

    if let Ok(mut guard) = ctrl_lock().lock() {
        *guard = Some(VoiceController {
            stop,
            handle: Some(handle),
            sensitivity: sens_arc,
        });
    }
}

fn spawn_enrollment_with<F>(sens: u8, notify_step: F)
where
    F: Fn(usize) + Send + 'static,
{
    stop_voice_listener();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cl = stop.clone();
    let sens_arc = Arc::new(AtomicU8::new(sens));

    let handle = thread::spawn(move || {
        let Some(mut cap) = AudioCapture::open() else {
            notify_step(99);
            return;
        };

        let mut templates: Vec<Vec<Vec<f32>>> = Vec::new();
        let mut speaker_vecs: Vec<Vec<f32>> = Vec::new();
        for step in 1..=3usize {
            if stop_cl.load(Ordering::Relaxed) {
                return;
            }
            notify_step(step);
            let thresh = sensitivity_rms_threshold(sens).min(0.016);
            if let Some(utt) = capture_one_utterance(&mut cap, &stop_cl, thresh) {
                let (feats, spk) = extract_features_with_speaker(&utt);
                if !feats.is_empty() && !spk.is_empty() {
                    templates.push(feats);
                    speaker_vecs.push(spk);
                }
            }
            thread::sleep(std::time::Duration::from_millis(250));
        }

        if templates.len() >= 2 {
            let prof = VoiceProfile {
                templates,
                speaker_vecs,
            };
            let _ = prof.save();
            notify_step(4);
        } else {
            notify_step(99);
        }
    });

    if let Ok(mut guard) = ctrl_lock().lock() {
        *guard = Some(VoiceController {
            stop,
            handle: Some(handle),
            sensitivity: sens_arc,
        });
    }
}

#[cfg(target_os = "windows")]
pub fn start_voice_listener(hwnd: HWND, sens: u8) {
    let hwnd_raw = hwnd.0 as isize;
    spawn_listener_with(sens, move || unsafe {
        let _ = PostMessageW(
            HWND(hwnd_raw as *mut _),
            WM_VOICE_WAKE,
            WPARAM(0),
            LPARAM(0),
        );
    });
}

#[cfg(target_os = "windows")]
pub fn start_voice_enrollment(hwnd: HWND, sens: u8) {
    let hwnd_raw = hwnd.0 as isize;
    spawn_enrollment_with(sens, move |step| unsafe {
        let _ = PostMessageW(
            HWND(hwnd_raw as *mut _),
            WM_VOICE_ENROLL_PROGRESS,
            WPARAM(step),
            LPARAM(0),
        );
    });
}

#[cfg(not(target_os = "windows"))]
pub fn start_voice_listener_cb<F>(sens: u8, cb: F)
where
    F: Fn(VoiceNotify) + Send + 'static,
{
    spawn_listener_with(sens, move || cb(VoiceNotify::Wake));
}

#[cfg(not(target_os = "windows"))]
pub fn start_voice_enrollment_cb<F>(sens: u8, cb: F)
where
    F: Fn(VoiceNotify) + Send + 'static,
{
    spawn_enrollment_with(sens, move |step| cb(VoiceNotify::EnrollStep(step)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_features_and_dtw_self_match() {
        let mut s1 = Vec::with_capacity(9600);
        for i in 0..9600 {
            let t = (i as f32) / 16000.0;
            let f = if i < 4800 { 180.0 } else { 145.0 };
            let env = ((t * PI / 0.6).sin()).max(0.1);
            let val = env * (0.6 * (2.0 * PI * f * t).sin() + 0.3 * (2.0 * PI * 3.0 * f * t).sin());
            s1.push((val * 12000.0) as i16);
        }
        let mut s_other = Vec::with_capacity(9600);
        for i in 0..9600 {
            let t = (i as f32) / 16000.0;
            let f = 310.0;
            let val = 0.6 * (2.0 * PI * f * t).sin() + 0.3 * (2.0 * PI * 4.2 * f * t).sin();
            s_other.push((val * 12000.0) as i16);
        }

        let (f1, spk1) = extract_features_with_speaker(&s1);
        let (f_other, spk_other) = extract_features_with_speaker(&s_other);
        assert!(!f1.is_empty());
        assert!(!f_other.is_empty());

        let self_dist = dtw_cosine_distance(&f1, &f1);
        let other_dist = dtw_cosine_distance(&f1, &f_other);
        let spk_dist = speaker_cosine_distance(&spk1, &spk_other);
        assert!(self_dist < 0.01);
        assert!(other_dist > self_dist);
        assert!(spk_dist > 0.05);
    }

    #[test]
    #[ignore]
    fn test_live_profile_and_mic() {
        if let Some(prof) = VoiceProfile::load() {
            println!("Loaded {} templates, {} speaker_vecs", prof.templates.len(), prof.speaker_vecs.len());
            for idx in 0..prof.templates.len() {
                // Leave-one-out self verification test on user's actual profile!
                let mut loo = prof.clone();
                let cand_t = loo.templates.remove(idx);
                let cand_s = if idx < loo.speaker_vecs.len() {
                    loo.speaker_vecs.remove(idx)
                } else {
                    Vec::new()
                };
                let matched = match_profile(&loo, &cand_t, &cand_s, 1);
                println!("Leave-one-out sample {} match (sens=1): {}", idx, matched);
                assert!(matched, "User's own sample {} failed leave-one-out match!", idx);

                // Impostor speaker (inverted/shifted formant timbre saying exact same word shape)
                if !cand_s.is_empty() {
                    let impostor_s: Vec<f32> = cand_s.iter().rev().copied().collect();
                    let imp_matched = match_profile(&loo, &cand_t, &impostor_s, 1);
                    println!("Impostor timbre with exact word {} match: {}", idx, imp_matched);
                    assert!(!imp_matched, "Impostor speaker should be rejected!");
                }
            }
        } else {
            println!("No voice_profile.json found");
        }
        if let Some(mut cap) = AudioCapture::open() {
            let stop = AtomicBool::new(false);
            for k in 0..6 {
                if let Some(chunk) = cap.next_chunk(&stop) {
                    println!("Chunk {}: len={} rms={:.5}", k, chunk.len(), rms_energy(&chunk));
                } else {
                    println!("Chunk {}: None", k);
                }
            }
        } else {
            println!("AudioCapture::open() FAILED!");
        }
    }
}
