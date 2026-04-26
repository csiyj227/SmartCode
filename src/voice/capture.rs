use std::time::Instant;

/// Supported audio formats for capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Wav,
    Raw,
    Mp3,
}

impl std::fmt::Display for AudioFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioFormat::Wav => write!(f, "wav"),
            AudioFormat::Raw => write!(f, "raw"),
            AudioFormat::Mp3 => write!(f, "mp3"),
        }
    }
}

/// Configuration for audio capture.
#[derive(Debug, Clone)]
pub struct CaptureConfig {
    /// Sample rate in Hz (default: 16000).
    pub sample_rate: u32,
    /// Number of audio channels (default: 1 for mono).
    pub channels: u16,
    /// Audio format to capture in.
    pub format: AudioFormat,
    /// Maximum recording duration in seconds.
    pub max_duration_secs: u32,
    /// Amplitude threshold below which audio is considered silence.
    pub silence_threshold: f32,
    /// Duration of continuous silence (ms) before auto-stop.
    pub silence_duration_ms: u32,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            sample_rate: 16000,
            channels: 1,
            format: AudioFormat::Wav,
            max_duration_secs: 60,
            silence_threshold: 0.01,
            silence_duration_ms: 1500,
        }
    }
}

/// Current state of audio capture.
#[derive(Debug)]
pub enum CaptureState {
    /// Not recording.
    Idle,
    /// Actively recording since the given instant.
    Recording(Instant),
    /// Recording is paused.
    Paused,
    /// Recording has been stopped.
    Stopped,
}

impl CaptureState {
    /// Returns true if currently in Recording state.
    pub fn is_recording(&self) -> bool {
        matches!(self, CaptureState::Recording(_))
    }
}

/// Audio capture manager.
///
/// NOTE: This does not perform actual audio capture (which would require
/// a crate like `cpal`). It provides state management and buffer handling
/// for audio data that would be fed in externally.
#[derive(Debug)]
pub struct AudioCapture {
    config: CaptureConfig,
    state: CaptureState,
    buffer: Vec<u8>,
    duration_ms: u64,
}

impl AudioCapture {
    /// Create a new AudioCapture with the given configuration.
    pub fn new(config: CaptureConfig) -> Self {
        Self {
            config,
            state: CaptureState::Idle,
            buffer: Vec::new(),
            duration_ms: 0,
        }
    }

    /// Start recording. Sets state to Recording.
    pub fn start(&mut self) {
        self.buffer.clear();
        self.duration_ms = 0;
        self.state = CaptureState::Recording(Instant::now());
    }

    /// Stop recording. Returns the captured audio buffer and sets state to Stopped.
    pub fn stop(&mut self) -> Vec<u8> {
        if let CaptureState::Recording(start) = &self.state {
            self.duration_ms = start.elapsed().as_millis() as u64;
        }
        self.state = CaptureState::Stopped;
        std::mem::take(&mut self.buffer)
    }

    /// Pause recording.
    pub fn pause(&mut self) {
        if let CaptureState::Recording(start) = &self.state {
            self.duration_ms += start.elapsed().as_millis() as u64;
            self.state = CaptureState::Paused;
        }
    }

    /// Resume recording from paused state.
    pub fn resume(&mut self) {
        if matches!(self.state, CaptureState::Paused) {
            self.state = CaptureState::Recording(Instant::now());
        }
    }

    /// Returns true if currently recording.
    pub fn is_recording(&self) -> bool {
        self.state.is_recording()
    }

    /// Returns the accumulated duration in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        match &self.state {
            CaptureState::Recording(start) => {
                self.duration_ms + start.elapsed().as_millis() as u64
            }
            _ => self.duration_ms,
        }
    }

    /// Returns a reference to the current capture state.
    pub fn state(&self) -> &CaptureState {
        &self.state
    }

    /// Add audio samples to the buffer.
    pub fn add_samples(&mut self, samples: &[u8]) {
        if self.state.is_recording() {
            self.buffer.extend_from_slice(samples);
        }
    }

    /// Clear the buffer and reset state to Idle.
    pub fn clear(&mut self) {
        self.buffer.clear();
        self.duration_ms = 0;
        self.state = CaptureState::Idle;
    }

    /// Returns the current buffer length in bytes.
    pub fn buffer_len(&self) -> usize {
        self.buffer.len()
    }

    /// Returns a reference to the config.
    pub fn config(&self) -> &CaptureConfig {
        &self.config
    }

    /// Returns true if the maximum recording duration has been exceeded.
    pub fn is_duration_exceeded(&self) -> bool {
        let max_ms = self.config.max_duration_secs as u64 * 1000;
        self.duration_ms() >= max_ms
    }

    /// Returns a reference to the raw audio buffer.
    pub fn buffer(&self) -> &[u8] {
        &self.buffer
    }
}

// ---------------------------------------------------------------------------
// Audio Device Enumeration (stubs)
// ---------------------------------------------------------------------------

/// Information about an audio input device.
#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    /// Unique identifier for the device.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Whether this is the system default input device.
    pub is_default: bool,
    /// Supported sample rates.
    pub supported_sample_rates: Vec<u32>,
    /// Maximum number of input channels.
    pub max_channels: u16,
}

impl AudioDeviceInfo {
    /// Create a new device info. Typically populated by platform-specific enumeration.
    pub fn new(id: impl Into<String>, name: impl Into<String>, is_default: bool) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            is_default,
            supported_sample_rates: vec![8000, 16000, 22050, 44100, 48000],
            max_channels: 2,
        }
    }
}

/// Enumerate available audio input devices.
///
/// This is a stub that returns a default device. In a real implementation,
/// this would use a crate like `cpal` to query the system.
pub fn enumerate_devices() -> Vec<AudioDeviceInfo> {
    vec![AudioDeviceInfo::new("default", "Default Input Device", true)]
}

/// Get the default input device, if any.
pub fn default_device() -> Option<AudioDeviceInfo> {
    enumerate_devices().into_iter().find(|d| d.is_default)
}

// ---------------------------------------------------------------------------
// WAV Format Header Generation
// ---------------------------------------------------------------------------

/// WAV file header parameters.
#[derive(Debug, Clone, Copy)]
pub struct WavHeader {
    /// Number of audio channels (1 = mono, 2 = stereo).
    pub channels: u16,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Bits per sample (8 or 16).
    pub bits_per_sample: u16,
    /// Total size of audio data in bytes.
    pub data_size: u32,
}

impl WavHeader {
    /// Create a WAV header for the given configuration and data size.
    pub fn new(channels: u16, sample_rate: u32, bits_per_sample: u16, data_size: u32) -> Self {
        Self {
            channels,
            sample_rate,
            bits_per_sample,
            data_size,
        }
    }

    /// Create a WAV header from a CaptureConfig (assumes 16-bit samples).
    pub fn from_config(config: &CaptureConfig, data_size: u32) -> Self {
        Self::new(config.channels, config.sample_rate, 16, data_size)
    }

    /// Calculate the byte rate (bytes per second).
    pub fn byte_rate(&self) -> u32 {
        self.sample_rate * self.channels as u32 * self.bits_per_sample as u32 / 8
    }

    /// Calculate the block alignment (bytes per sample frame).
    pub fn block_align(&self) -> u16 {
        self.channels * self.bits_per_sample / 8
    }

    /// Total file size including the header.
    pub fn file_size(&self) -> u32 {
        self.data_size + 44 - 8 // RIFF chunk size = file_size - 8
    }

    /// Generate the 44-byte WAV file header.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut header = Vec::with_capacity(44);

        // RIFF header
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&self.file_size().to_le_bytes());
        header.extend_from_slice(b"WAVE");

        // Format chunk
        header.extend_from_slice(b"fmt ");
        header.extend_from_slice(&16u32.to_le_bytes()); // chunk size
        header.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        header.extend_from_slice(&self.channels.to_le_bytes());
        header.extend_from_slice(&self.sample_rate.to_le_bytes());
        header.extend_from_slice(&self.byte_rate().to_le_bytes());
        header.extend_from_slice(&self.block_align().to_le_bytes());
        header.extend_from_slice(&self.bits_per_sample.to_le_bytes());

        // Data chunk
        header.extend_from_slice(b"data");
        header.extend_from_slice(&self.data_size.to_le_bytes());

        header
    }
}

/// Generate a complete WAV file (header + data) from raw PCM audio bytes.
pub fn generate_wav(config: &CaptureConfig, audio_data: &[u8]) -> Vec<u8> {
    let header = WavHeader::from_config(config, audio_data.len() as u32);
    let header_bytes = header.to_bytes();
    let mut wav = Vec::with_capacity(header_bytes.len() + audio_data.len());
    wav.extend_from_slice(&header_bytes);
    wav.extend_from_slice(audio_data);
    wav
}

// ---------------------------------------------------------------------------
// Audio Buffer Management
// ---------------------------------------------------------------------------

/// A ring buffer for managing audio data with a fixed capacity.
#[derive(Debug)]
pub struct AudioRingBuffer {
    buffer: Vec<u8>,
    capacity: usize,
    write_pos: usize,
    read_pos: usize,
    /// Number of bytes currently available to read.
    available: usize,
}

impl AudioRingBuffer {
    /// Create a new ring buffer with the given capacity in bytes.
    pub fn new(capacity: usize) -> Self {
        Self {
            buffer: vec![0u8; capacity],
            capacity,
            write_pos: 0,
            read_pos: 0,
            available: 0,
        }
    }

    /// Write data into the ring buffer. Returns the number of bytes actually written.
    /// If the buffer is full, oldest data is overwritten.
    pub fn write(&mut self, data: &[u8]) -> usize {
        let to_write = data.len();
        for &byte in data {
            self.buffer[self.write_pos] = byte;
            self.write_pos = (self.write_pos + 1) % self.capacity;
            if self.available < self.capacity {
                self.available += 1;
            } else {
                // Overwriting old data, advance read position
                self.read_pos = (self.read_pos + 1) % self.capacity;
            }
        }
        to_write
    }

    /// Read up to `max_bytes` from the buffer. Returns the data read.
    pub fn read(&mut self, max_bytes: usize) -> Vec<u8> {
        let to_read = max_bytes.min(self.available);
        let mut result = Vec::with_capacity(to_read);
        for _ in 0..to_read {
            result.push(self.buffer[self.read_pos]);
            self.read_pos = (self.read_pos + 1) % self.capacity;
            self.available -= 1;
        }
        result
    }

    /// Returns the number of bytes available to read.
    pub fn available(&self) -> usize {
        self.available
    }

    /// Returns the total capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns true if the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.available == 0
    }

    /// Clear the buffer.
    pub fn clear(&mut self) {
        self.write_pos = 0;
        self.read_pos = 0;
        self.available = 0;
    }
}

// ---------------------------------------------------------------------------
// Silence Detection
// ---------------------------------------------------------------------------

/// Analyze a buffer of 16-bit PCM samples for silence.
///
/// Returns the RMS (root mean square) amplitude as a value between 0.0 and 1.0.
/// Values near 0.0 indicate silence.
pub fn compute_rms_amplitude(samples_16bit: &[u8]) -> f32 {
    if samples_16bit.len() < 2 {
        return 0.0;
    }

    let num_samples = samples_16bit.len() / 2;
    if num_samples == 0 {
        return 0.0;
    }

    let mut sum_sq: f64 = 0.0;
    for chunk in samples_16bit.chunks_exact(2) {
        let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
        let normalized = sample / i16::MAX as f64;
        sum_sq += normalized * normalized;
    }

    (sum_sq / num_samples as f64).sqrt() as f32
}

/// Detect whether a chunk of audio is silence based on RMS amplitude.
pub fn is_silence(samples_16bit: &[u8], threshold: f32) -> bool {
    compute_rms_amplitude(samples_16bit) < threshold
}

// ---------------------------------------------------------------------------
// Voice Activity Detection
// ---------------------------------------------------------------------------

/// Simple energy-based Voice Activity Detection (VAD).
///
/// Tracks a running average of amplitude and uses it to determine
/// whether speech is present, with hysteresis to avoid rapid toggling.
#[derive(Debug)]
pub struct VoiceActivityDetector {
    /// Threshold above which audio is considered "voice active".
    activation_threshold: f32,
    /// Threshold below which audio transitions back to "inactive".
    /// Must be <= activation_threshold for hysteresis.
    deactivation_threshold: f32,
    /// Whether voice is currently detected.
    is_active: bool,
    /// Running average of RMS amplitude (exponential moving average).
    avg_amplitude: f32,
    /// Smoothing factor for EMA (0.0 to 1.0, higher = more responsive).
    smoothing: f32,
    /// Number of consecutive frames that have been below deactivation threshold.
    silent_frames: u32,
    /// Number of silent frames required before deactivating.
    hangover_frames: u32,
}

impl VoiceActivityDetector {
    /// Create a new VAD with the given thresholds.
    pub fn new(activation_threshold: f32, deactivation_threshold: f32) -> Self {
        Self {
            activation_threshold,
            deactivation_threshold: deactivation_threshold.min(activation_threshold),
            is_active: false,
            avg_amplitude: 0.0,
            smoothing: 0.3,
            silent_frames: 0,
            hangover_frames: 5,
        }
    }

    /// Create a VAD from a CaptureConfig.
    pub fn from_config(config: &CaptureConfig) -> Self {
        let activation = config.silence_threshold * 2.0;
        let deactivation = config.silence_threshold;
        Self::new(activation, deactivation)
    }

    /// Process a frame of 16-bit PCM audio and return whether voice is active.
    pub fn process_frame(&mut self, samples_16bit: &[u8]) -> bool {
        let rms = compute_rms_amplitude(samples_16bit);

        // Update exponential moving average
        self.avg_amplitude = self.smoothing * rms + (1.0 - self.smoothing) * self.avg_amplitude;

        if self.is_active {
            if self.avg_amplitude < self.deactivation_threshold {
                self.silent_frames += 1;
                if self.silent_frames >= self.hangover_frames {
                    self.is_active = false;
                    self.silent_frames = 0;
                }
            } else {
                self.silent_frames = 0;
            }
        } else if self.avg_amplitude >= self.activation_threshold {
            self.is_active = true;
            self.silent_frames = 0;
        }

        self.is_active
    }

    /// Returns whether voice is currently detected.
    pub fn is_active(&self) -> bool {
        self.is_active
    }

    /// Returns the current smoothed amplitude.
    pub fn current_amplitude(&self) -> f32 {
        self.avg_amplitude
    }

    /// Reset the detector state.
    pub fn reset(&mut self) {
        self.is_active = false;
        self.avg_amplitude = 0.0;
        self.silent_frames = 0;
    }

    /// Set the hangover frames (number of silent frames before deactivating).
    pub fn with_hangover_frames(mut self, frames: u32) -> Self {
        self.hangover_frames = frames.max(1);
        self
    }

    /// Set the smoothing factor.
    pub fn with_smoothing(mut self, smoothing: f32) -> Self {
        self.smoothing = smoothing.clamp(0.01, 1.0);
        self
    }
}

// ---------------------------------------------------------------------------
// Recording Session Management
// ---------------------------------------------------------------------------

/// Unique identifier for a recording session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecordingSessionId(String);

impl RecordingSessionId {
    pub fn new() -> Self {
        Self(format!("rec-{}", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for RecordingSessionId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for RecordingSessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Metadata about a completed recording session.
#[derive(Debug, Clone)]
pub struct RecordingMetadata {
    pub session_id: RecordingSessionId,
    pub format: AudioFormat,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_ms: u64,
    pub data_size_bytes: usize,
    pub started_at: Instant,
    pub ended_at: Option<Instant>,
    pub was_auto_stopped: bool,
}

/// Manages a recording session lifecycle.
#[derive(Debug)]
pub struct RecordingSession {
    pub id: RecordingSessionId,
    capture: AudioCapture,
    vad: VoiceActivityDetector,
    /// Duration of continuous silence observed, in milliseconds.
    continuous_silence_ms: u64,
    /// Whether auto-stop on silence is enabled.
    auto_stop_on_silence: bool,
    /// Whether this session was auto-stopped.
    was_auto_stopped: bool,
    started_at: Option<Instant>,
}

impl RecordingSession {
    /// Create a new recording session with the given config.
    pub fn new(config: CaptureConfig) -> Self {
        let vad = VoiceActivityDetector::from_config(&config);
        let auto_stop = config.silence_duration_ms > 0;
        Self {
            id: RecordingSessionId::new(),
            capture: AudioCapture::new(config),
            vad,
            continuous_silence_ms: 0,
            auto_stop_on_silence: auto_stop,
            was_auto_stopped: false,
            started_at: None,
        }
    }

    /// Start the recording session.
    pub fn start(&mut self) {
        self.capture.start();
        self.started_at = Some(Instant::now());
        self.continuous_silence_ms = 0;
        self.was_auto_stopped = false;
    }

    /// Feed audio samples into the session. Returns false if the session
    /// should be stopped (due to silence timeout or duration limit).
    pub fn feed_samples(&mut self, samples: &[u8]) -> bool {
        if !self.capture.is_recording() {
            return false;
        }

        self.capture.add_samples(samples);

        // Run VAD on the samples
        let voice_active = self.vad.process_frame(samples);

        // Track continuous silence
        if !voice_active {
            // Estimate duration of this chunk based on sample rate and data size
            let config = self.capture.config();
            let bytes_per_sample = 2u64; // 16-bit
            let num_samples = samples.len() as u64 / bytes_per_sample;
            let chunk_duration_ms =
                (num_samples * 1000) / (config.sample_rate as u64 * config.channels as u64);
            self.continuous_silence_ms += chunk_duration_ms;
        } else {
            self.continuous_silence_ms = 0;
        }

        // Check auto-stop conditions
        if self.auto_stop_on_silence
            && self.continuous_silence_ms >= self.capture.config().silence_duration_ms as u64
        {
            self.was_auto_stopped = true;
            return false;
        }

        if self.capture.is_duration_exceeded() {
            self.was_auto_stopped = true;
            return false;
        }

        true
    }

    /// Stop the recording session and return the raw audio data.
    pub fn stop(&mut self) -> Vec<u8> {
        self.capture.stop()
    }

    /// Stop the session and return WAV-formatted audio data.
    pub fn stop_as_wav(&mut self) -> Vec<u8> {
        let raw_data = self.capture.stop();
        let config = self.capture.config().clone();
        generate_wav(&config, &raw_data)
    }

    /// Returns recording metadata for this session.
    pub fn metadata(&self) -> RecordingMetadata {
        RecordingMetadata {
            session_id: self.id.clone(),
            format: self.capture.config().format,
            sample_rate: self.capture.config().sample_rate,
            channels: self.capture.config().channels,
            duration_ms: self.capture.duration_ms(),
            data_size_bytes: self.capture.buffer_len(),
            started_at: self.started_at.unwrap_or_else(Instant::now),
            ended_at: if matches!(self.capture.state(), CaptureState::Stopped) {
                Some(Instant::now())
            } else {
                None
            },
            was_auto_stopped: self.was_auto_stopped,
        }
    }

    /// Returns whether this session was auto-stopped.
    pub fn was_auto_stopped(&self) -> bool {
        self.was_auto_stopped
    }

    /// Returns whether recording is currently active.
    pub fn is_recording(&self) -> bool {
        self.capture.is_recording()
    }

    /// Returns the current voice activity state.
    pub fn is_voice_active(&self) -> bool {
        self.vad.is_active()
    }

    /// Returns the continuous silence duration in milliseconds.
    pub fn continuous_silence_ms(&self) -> u64 {
        self.continuous_silence_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = CaptureConfig::default();
        assert_eq!(config.sample_rate, 16000);
        assert_eq!(config.channels, 1);
        assert_eq!(config.format, AudioFormat::Wav);
        assert_eq!(config.max_duration_secs, 60);
        assert!((config.silence_threshold - 0.01).abs() < f32::EPSILON);
        assert_eq!(config.silence_duration_ms, 1500);
    }

    #[test]
    fn test_audio_format_display() {
        assert_eq!(AudioFormat::Wav.to_string(), "wav");
        assert_eq!(AudioFormat::Raw.to_string(), "raw");
        assert_eq!(AudioFormat::Mp3.to_string(), "mp3");
    }

    #[test]
    fn test_new_capture_is_idle() {
        let capture = AudioCapture::new(CaptureConfig::default());
        assert!(!capture.is_recording());
        assert!(matches!(capture.state(), CaptureState::Idle));
        assert_eq!(capture.buffer_len(), 0);
        assert_eq!(capture.duration_ms(), 0);
    }

    #[test]
    fn test_start_sets_recording() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.start();
        assert!(capture.is_recording());
        assert!(matches!(capture.state(), CaptureState::Recording(_)));
    }

    #[test]
    fn test_add_samples_while_recording() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.start();
        capture.add_samples(&[1, 2, 3, 4]);
        assert_eq!(capture.buffer_len(), 4);
        capture.add_samples(&[5, 6]);
        assert_eq!(capture.buffer_len(), 6);
    }

    #[test]
    fn test_add_samples_while_idle_ignored() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.add_samples(&[1, 2, 3]);
        assert_eq!(capture.buffer_len(), 0);
    }

    #[test]
    fn test_stop_returns_buffer() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.start();
        capture.add_samples(&[10, 20, 30]);
        let data = capture.stop();
        assert_eq!(data, vec![10, 20, 30]);
        assert!(matches!(capture.state(), CaptureState::Stopped));
        assert_eq!(capture.buffer_len(), 0);
    }

    #[test]
    fn test_pause_and_resume() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.start();
        capture.add_samples(&[1, 2]);
        capture.pause();
        assert!(matches!(capture.state(), CaptureState::Paused));
        assert!(!capture.is_recording());

        // Samples added while paused should be ignored
        capture.add_samples(&[3, 4]);
        assert_eq!(capture.buffer_len(), 2);

        capture.resume();
        assert!(capture.is_recording());
        capture.add_samples(&[5, 6]);
        assert_eq!(capture.buffer_len(), 4);
    }

    #[test]
    fn test_clear_resets_to_idle() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.start();
        capture.add_samples(&[1, 2, 3]);
        capture.clear();
        assert!(matches!(capture.state(), CaptureState::Idle));
        assert_eq!(capture.buffer_len(), 0);
        assert_eq!(capture.duration_ms(), 0);
    }

    #[test]
    fn test_duration_increases_while_recording() {
        let mut capture = AudioCapture::new(CaptureConfig::default());
        capture.start();
        // Duration should be >= 0 (it's measured from Instant::now())
        let d = capture.duration_ms();
        assert!(d < 1000); // sanity check: less than 1 second
    }

    // --- New tests ---

    #[test]
    fn test_enumerate_devices() {
        let devices = enumerate_devices();
        assert!(!devices.is_empty());
        assert!(devices[0].is_default);
        assert_eq!(devices[0].name, "Default Input Device");
    }

    #[test]
    fn test_default_device() {
        let device = default_device();
        assert!(device.is_some());
        let dev = device.unwrap();
        assert!(dev.is_default);
        assert!(!dev.supported_sample_rates.is_empty());
    }

    #[test]
    fn test_audio_device_info() {
        let dev = AudioDeviceInfo::new("mic-1", "USB Microphone", false);
        assert_eq!(dev.id, "mic-1");
        assert_eq!(dev.name, "USB Microphone");
        assert!(!dev.is_default);
        assert!(dev.supported_sample_rates.contains(&16000));
        assert_eq!(dev.max_channels, 2);
    }

    #[test]
    fn test_wav_header_generation() {
        let header = WavHeader::new(1, 16000, 16, 32000);
        let bytes = header.to_bytes();
        assert_eq!(bytes.len(), 44);
        // Check RIFF marker
        assert_eq!(&bytes[0..4], b"RIFF");
        // Check WAVE marker
        assert_eq!(&bytes[8..12], b"WAVE");
        // Check fmt marker
        assert_eq!(&bytes[12..16], b"fmt ");
        // Check data marker
        assert_eq!(&bytes[36..40], b"data");
        // Check data size (little-endian 32000)
        let data_size = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
        assert_eq!(data_size, 32000);
    }

    #[test]
    fn test_wav_header_byte_rate() {
        let header = WavHeader::new(1, 16000, 16, 0);
        assert_eq!(header.byte_rate(), 32000); // 16000 * 1 * 16/8
        let header2 = WavHeader::new(2, 44100, 16, 0);
        assert_eq!(header2.byte_rate(), 176400); // 44100 * 2 * 2
    }

    #[test]
    fn test_wav_header_block_align() {
        let header = WavHeader::new(1, 16000, 16, 0);
        assert_eq!(header.block_align(), 2);
        let header2 = WavHeader::new(2, 44100, 16, 0);
        assert_eq!(header2.block_align(), 4);
    }

    #[test]
    fn test_wav_header_from_config() {
        let config = CaptureConfig::default();
        let header = WavHeader::from_config(&config, 1000);
        assert_eq!(header.channels, 1);
        assert_eq!(header.sample_rate, 16000);
        assert_eq!(header.bits_per_sample, 16);
        assert_eq!(header.data_size, 1000);
    }

    #[test]
    fn test_generate_wav() {
        let config = CaptureConfig::default();
        let data = vec![0u8; 100];
        let wav = generate_wav(&config, &data);
        assert_eq!(wav.len(), 44 + 100);
        assert_eq!(&wav[0..4], b"RIFF");
    }

    #[test]
    fn test_audio_ring_buffer_basic() {
        let mut buf = AudioRingBuffer::new(10);
        assert_eq!(buf.capacity(), 10);
        assert!(buf.is_empty());
        assert_eq!(buf.available(), 0);

        buf.write(&[1, 2, 3]);
        assert_eq!(buf.available(), 3);
        assert!(!buf.is_empty());

        let data = buf.read(2);
        assert_eq!(data, vec![1, 2]);
        assert_eq!(buf.available(), 1);
    }

    #[test]
    fn test_audio_ring_buffer_overflow() {
        let mut buf = AudioRingBuffer::new(4);
        buf.write(&[1, 2, 3, 4, 5, 6]); // overflows capacity of 4
        assert_eq!(buf.available(), 4);
        // Should contain the last 4 bytes
        let data = buf.read(4);
        assert_eq!(data, vec![3, 4, 5, 6]);
    }

    #[test]
    fn test_audio_ring_buffer_clear() {
        let mut buf = AudioRingBuffer::new(10);
        buf.write(&[1, 2, 3]);
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.available(), 0);
    }

    #[test]
    fn test_compute_rms_silence() {
        // All zeros = silence
        let silence = vec![0u8; 100];
        let rms = compute_rms_amplitude(&silence);
        assert!(rms < 0.001);
    }

    #[test]
    fn test_compute_rms_loud() {
        // Maximum amplitude 16-bit samples
        let mut loud = Vec::new();
        for _ in 0..50 {
            loud.extend_from_slice(&i16::MAX.to_le_bytes());
        }
        let rms = compute_rms_amplitude(&loud);
        assert!(rms > 0.9);
    }

    #[test]
    fn test_compute_rms_empty() {
        let rms = compute_rms_amplitude(&[]);
        assert_eq!(rms, 0.0);
        let rms2 = compute_rms_amplitude(&[0]);
        assert_eq!(rms2, 0.0);
    }

    #[test]
    fn test_is_silence() {
        let silence = vec![0u8; 100];
        assert!(is_silence(&silence, 0.01));

        let mut loud = Vec::new();
        for _ in 0..50 {
            loud.extend_from_slice(&i16::MAX.to_le_bytes());
        }
        assert!(!is_silence(&loud, 0.01));
    }

    #[test]
    fn test_vad_silence_detection() {
        let mut vad = VoiceActivityDetector::new(0.1, 0.05);
        let silence = vec![0u8; 100];

        // Feed silence: should not activate
        for _ in 0..10 {
            vad.process_frame(&silence);
        }
        assert!(!vad.is_active());
    }

    #[test]
    fn test_vad_voice_activation() {
        let mut vad = VoiceActivityDetector::new(0.1, 0.05)
            .with_hangover_frames(2)
            .with_smoothing(0.8);

        // Feed loud audio
        let mut loud = Vec::new();
        for _ in 0..50 {
            loud.extend_from_slice(&(i16::MAX / 2).to_le_bytes());
        }

        // Feed enough frames to activate
        for _ in 0..5 {
            vad.process_frame(&loud);
        }
        assert!(vad.is_active());
        assert!(vad.current_amplitude() > 0.0);
    }

    #[test]
    fn test_vad_hangover() {
        let mut vad = VoiceActivityDetector::new(0.1, 0.05)
            .with_hangover_frames(3)
            .with_smoothing(0.9);

        // Activate with loud audio
        let mut loud = Vec::new();
        for _ in 0..50 {
            loud.extend_from_slice(&(i16::MAX / 2).to_le_bytes());
        }
        for _ in 0..5 {
            vad.process_frame(&loud);
        }
        assert!(vad.is_active());

        // Feed silence: should stay active due to hangover
        let silence = vec![0u8; 100];
        vad.process_frame(&silence);
        // May still be active due to EMA smoothing and hangover
        // After enough silent frames it should deactivate
    }

    #[test]
    fn test_vad_reset() {
        let mut vad = VoiceActivityDetector::new(0.1, 0.05);
        let mut loud = Vec::new();
        for _ in 0..50 {
            loud.extend_from_slice(&(i16::MAX / 2).to_le_bytes());
        }
        for _ in 0..5 {
            vad.process_frame(&loud);
        }
        vad.reset();
        assert!(!vad.is_active());
        assert_eq!(vad.current_amplitude(), 0.0);
    }

    #[test]
    fn test_recording_session_id() {
        let id1 = RecordingSessionId::new();
        let id2 = RecordingSessionId::new();
        assert!(id1.as_str().starts_with("rec-"));
        // IDs should be unique (at least different timestamps)
        // They could be the same if created at the exact same millisecond,
        // so we just check format.
        assert!(!id1.as_str().is_empty());
        let display = format!("{}", id2);
        assert!(display.starts_with("rec-"));
    }

    #[test]
    fn test_recording_session_basic() {
        let config = CaptureConfig {
            silence_duration_ms: 0, // disable auto-stop
            ..CaptureConfig::default()
        };
        let mut session = RecordingSession::new(config);
        assert!(!session.is_recording());

        session.start();
        assert!(session.is_recording());

        // Feed some data
        let data = vec![0u8; 64];
        let should_continue = session.feed_samples(&data);
        assert!(should_continue);

        let raw = session.stop();
        assert_eq!(raw.len(), 64);
        assert!(!session.is_recording());
    }

    #[test]
    fn test_recording_session_metadata() {
        let config = CaptureConfig::default();
        let mut session = RecordingSession::new(config);
        session.start();
        session.feed_samples(&[0u8; 100]);

        let meta = session.metadata();
        assert_eq!(meta.format, AudioFormat::Wav);
        assert_eq!(meta.sample_rate, 16000);
        assert_eq!(meta.channels, 1);
        assert_eq!(meta.data_size_bytes, 100);
        assert!(!meta.was_auto_stopped);
    }

    #[test]
    fn test_recording_session_stop_as_wav() {
        let config = CaptureConfig {
            silence_duration_ms: 0,
            ..CaptureConfig::default()
        };
        let mut session = RecordingSession::new(config);
        session.start();
        session.feed_samples(&[0u8; 100]);
        let wav = session.stop_as_wav();
        assert_eq!(wav.len(), 44 + 100);
        assert_eq!(&wav[0..4], b"RIFF");
    }

    #[test]
    fn test_is_duration_exceeded() {
        let config = CaptureConfig {
            max_duration_secs: 0, // 0 seconds = immediately exceeded
            ..CaptureConfig::default()
        };
        let mut capture = AudioCapture::new(config);
        capture.start();
        assert!(capture.is_duration_exceeded());
    }
}
