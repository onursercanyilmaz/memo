use crate::config::app_data_dir;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{
    waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart,
    waveInStop, waveInUnprepareHeader, CALLBACK_EVENT, HWAVEIN, WAVEFORMATEX, WAVEHDR,
    WAVE_FORMAT_PCM, WAVE_MAPPER,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_VOICE_WAKE: u32 = 0x8000 + 4; // WM_APP + 4
pub const WM_VOICE_ENROLL_PROGRESS: u32 = 0x8000 + 5; // WM_APP + 5

const SAMPLE_RATE: u32 = 16_000;
const CHUNK_SAMPLES: usize = 800; // 50 ms at 16 kHz
const NUM_BANDS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VoiceProfile {
    pub templates: Vec<Vec<Vec<f32>>>,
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
        0 => 0.045, // Yakın / Sıkı (yan masayı eler)
        2 => 0.015, // Geniş / Hassas
        _ => 0.025, // Orta
    }
}

fn sensitivity_dtw_threshold(sens: u8) -> f32 {
    match sens {
        0 => 0.17,
        2 => 0.29,
        _ => 0.22,
    }
}

/// Extracts a sequence of L2-normalized, cepstral-mean-subtracted 16-band
/// log-spectral feature vectors for speaker + word verification.
pub fn extract_features(samples: &[i16]) -> Vec<Vec<f32>> {
    if samples.len() < 800 {
        return Vec::new();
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

    // Precompute Goertzel coefficients for each band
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
        return Vec::new();
    }

    // Cepstral / Spectral Mean Subtraction (removes mic color, keeps speaker + word shape)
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

    frames
}

pub fn dtw_cosine_distance(a: &[Vec<f32>], b: &[Vec<f32>]) -> f32 {
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        return 1.0;
    }
    // Reject extreme length mismatches (>2.2x)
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

pub fn match_profile(profile: &VoiceProfile, candidate: &[Vec<f32>], sens: u8) -> bool {
    if candidate.is_empty() || profile.templates.is_empty() {
        return false;
    }
    let thresh = sensitivity_dtw_threshold(sens);
    profile
        .templates
        .iter()
        .map(|t| dtw_cosine_distance(t, candidate))
        .fold(f32::MAX, f32::min)
        <= thresh
}

struct AudioCapture {
    hwi: HWAVEIN,
    event: HANDLE,
    buffers: [Vec<i16>; 2],
    headers: [Box<WAVEHDR>; 2],
}

impl AudioCapture {
    unsafe fn open() -> Option<Self> {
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

    unsafe fn next_chunk(&mut self, stop: &AtomicBool) -> Option<Vec<i16>> {
        while !stop.load(Ordering::Relaxed) {
            for idx in 0..2 {
                // WHDR_DONE = 0x00000001
                if (self.headers[idx].dwFlags & 1) != 0 {
                    let count = (self.headers[idx].dwBytesRecorded as usize) / 2;
                    let out = self.buffers[idx][..count].to_vec();
                    self.headers[idx].dwFlags &= !1;
                    waveInAddBuffer(
                        self.hwi,
                        self.headers[idx].as_mut(),
                        std::mem::size_of::<WAVEHDR>() as u32,
                    );
                    return Some(out);
                }
            }
            let _ = WaitForSingleObject(self.event, 100);
        }
        None
    }
}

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

    while let Some(chunk) = unsafe { cap.next_chunk(stop) } {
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
                pre_roll = chunk; // keep last 50ms
            }
        } else {
            utterance.extend_from_slice(&chunk);
            if rms < rms_thresh * 0.65 {
                silence_hits += 1;
            } else {
                silence_hits = 0;
            }
            // Stop after 200ms silence or max 1.3s utterance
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

pub fn start_voice_listener(hwnd: HWND, sens: u8) {
    stop_voice_listener();
    let Some(profile) = VoiceProfile::load() else {
        return;
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cl = stop.clone();
    let sens_arc = Arc::new(AtomicU8::new(sens));
    let sens_cl = sens_arc.clone();
    let hwnd_raw = hwnd.0 as isize;

    let handle = thread::spawn(move || {
        let Some(mut cap) = (unsafe { AudioCapture::open() }) else {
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
            let feats = extract_features(&utt);
            if match_profile(&profile, &feats, s) {
                last_wake = std::time::Instant::now();
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_VOICE_WAKE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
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

pub fn start_voice_enrollment(hwnd: HWND, sens: u8) {
    stop_voice_listener();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cl = stop.clone();
    let sens_arc = Arc::new(AtomicU8::new(sens));
    let hwnd_raw = hwnd.0 as isize;

    let handle = thread::spawn(move || {
        let Some(mut cap) = (unsafe { AudioCapture::open() }) else {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_VOICE_ENROLL_PROGRESS,
                    WPARAM(99), // error
                    LPARAM(0),
                );
            }
            return;
        };

        let mut templates: Vec<Vec<Vec<f32>>> = Vec::new();
        for step in 1..=3usize {
            if stop_cl.load(Ordering::Relaxed) {
                return;
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_VOICE_ENROLL_PROGRESS,
                    WPARAM(step),
                    LPARAM(0),
                );
            }
            let thresh = sensitivity_rms_threshold(sens).min(0.022);
            if let Some(utt) = capture_one_utterance(&mut cap, &stop_cl, thresh) {
                let feats = extract_features(&utt);
                if !feats.is_empty() {
                    templates.push(feats);
                }
            }
            thread::sleep(std::time::Duration::from_millis(250));
        }

        if templates.len() >= 2 {
            let prof = VoiceProfile { templates };
            let _ = prof.save();
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_VOICE_ENROLL_PROGRESS,
                    WPARAM(4), // done
                    LPARAM(0),
                );
            }
        } else {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_VOICE_ENROLL_PROGRESS,
                    WPARAM(99),
                    LPARAM(0),
                );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_features_and_dtw_self_match() {
        // Synthesize a two-syllable harmonic utterance ("Me-mo" proxy)
        let mut s1 = Vec::with_capacity(9600);
        for i in 0..9600 {
            let t = (i as f32) / 16000.0;
            let f = if i < 4800 { 180.0 } else { 145.0 };
            let env = ((t * PI / 0.6).sin()).max(0.1);
            let val = env * (0.6 * (2.0 * PI * f * t).sin() + 0.3 * (2.0 * PI * 3.0 * f * t).sin());
            s1.push((val * 12000.0) as i16);
        }
        // Different speaker pitch/formant
        let mut s_other = Vec::with_capacity(9600);
        for i in 0..9600 {
            let t = (i as f32) / 16000.0;
            let f = 310.0;
            let val = 0.6 * (2.0 * PI * f * t).sin() + 0.3 * (2.0 * PI * 4.2 * f * t).sin();
            s_other.push((val * 12000.0) as i16);
        }

        let f1 = extract_features(&s1);
        let f_other = extract_features(&s_other);
        assert!(!f1.is_empty());
        assert!(!f_other.is_empty());

        let self_dist = dtw_cosine_distance(&f1, &f1);
        let other_dist = dtw_cosine_distance(&f1, &f_other);
        assert!(self_dist < 0.01);
        assert!(other_dist > self_dist);
    }
}
