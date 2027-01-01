//! Centralized application configuration.
//!
//! Single struct with `Default` + flat zero-dependency parser for
//! `~/.config/linux-speaker/config.toml`.
//! See MVP_SPEC.md section 2 and docs/design/auto-flush.md section 3.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DictationMode {
    #[default]
    AutoFlush,
    Batch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InserterBackend {
    #[default]
    Auto,
    Dotool,
    Ydotool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SttBackend {
    #[cfg_attr(feature = "tinyasr", default)]
    TinyAsr,
    #[cfg_attr(not(feature = "tinyasr"), default)]
    Parakeet,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VadConfig {
    /// Duration of a single analyzed PCM frame (ms). Default: 20.
    pub frame_ms: u32,
    /// Continuous silence required to flush the segment (ms). Default: 900.
    pub silence_flush_ms: u32,
    /// Minimum active speech duration to accept a segment (ms). Default: 400.
    pub min_speech_ms: u32,
    /// Maximum segment duration before forced cut (ms). Default: 20000.
    pub max_segment_ms: u32,
    /// Trailing window in which to search for minimum energy on forced cut (ms). Default: 2000.
    pub smart_cut_window_ms: u32,
    /// Audio kept before speech trigger to avoid cutting the first consonant (ms). Default: 300.
    pub pre_roll_ms: u32,
    /// Silence tail kept after speech ends to avoid truncating the last syllable (ms). Default: 250.
    pub post_roll_ms: u32,
    /// Absolute minimum RMS threshold (0.0..=1.0) to consider a frame as speech. Default: 0.012.
    pub min_speech_rms: f32,
    /// Enable adaptive background noise estimation. Default: true.
    pub adaptive_vad: bool,
    /// EMA factor (0.0..=1.0) to update noise_floor during silence. Default: 0.05.
    pub noise_floor_alpha: f32,
    /// Multiplier on noise_floor to open speech (high hysteresis). Default: 2.5.
    pub start_snr_ratio: f32,
    /// Multiplier on noise_floor to keep speech open (low hysteresis). Default: 1.6.
    pub stop_snr_ratio: f32,
    /// Maximum capacity of the FIFO queue between capture and STT worker. Default: 8.
    pub max_queue_segments: usize,
    /// If true, periodically prints RMS, noise_floor and VAD state to stderr for tuning. Default: false.
    pub vad_debug: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// evdev codes of the global hotkey (default 70 = KEY_SCROLLLOCK).
    pub hotkey_code: u16,
    /// Path to the parakeet-cli binary.
    pub parakeet_bin: PathBuf,
    /// Path to the GGML model.
    pub model_path: PathBuf,
    /// CPU threads for parakeet-cli.
    pub threads: u32,
    /// Temporary WAV file written by pw-record.
    pub audio_tmp_path: PathBuf,
    /// Audio sample rate (Hz).
    pub sample_rate: u32,
    /// Backend for text insertion (`auto` default, `dotool` or `ydotool`).
    pub inserter_backend: InserterBackend,
    /// Client binary for text insertion (dotoold/dotoolc).
    pub dotool_client_bin: PathBuf,
    /// Client binary for text insertion via ydotool.
    pub ydotool_client_bin: PathBuf,
    /// Dictation mode.
    pub mode: DictationMode,
    /// Selected STT backend: default `tinyasr` if the matching feature is enabled,
    /// otherwise `parakeet`.
    pub stt_backend: SttBackend,
    /// Path to the TinyASR model (.tzf).
    pub tinyasr_model_path: PathBuf,
    /// Path to the Silero VAD model for TinyASR (.onnx).
    pub tinyasr_vad_path: PathBuf,
    /// Path to the TinyLID model for automatic language detection (.bin).
    pub tinyasr_lid_path: PathBuf,
    /// Language for TinyASR (`"auto"` with tinylid, or fixed language e.g. `"it"`, `"en"`, `"es"`).
    pub tinyasr_lang: String,
    /// VAD parameters for AutoFlush mode.
    pub vad: VadConfig,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            frame_ms: 20,
            silence_flush_ms: 900,
            min_speech_ms: 400,
            max_segment_ms: 20000,
            smart_cut_window_ms: 2000,
            pre_roll_ms: 300,
            post_roll_ms: 250,
            min_speech_rms: 0.012,
            adaptive_vad: true,
            noise_floor_alpha: 0.05,
            start_snr_ratio: 2.5,
            stop_snr_ratio: 1.6,
            max_queue_segments: 8,
            vad_debug: false,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let models_dir = default_models_dir();
        Self {
            hotkey_code: 70,
            parakeet_bin: PathBuf::from("/opt/WhisperCpp/whisper.cpp/build/bin/parakeet-cli"),
            model_path: PathBuf::from(
                "/opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
            ),
            threads: 8,
            audio_tmp_path: PathBuf::from("/tmp/linux-speaker.wav"),
            sample_rate: 16000,
            inserter_backend: InserterBackend::Auto,
            dotool_client_bin: PathBuf::from("dotoolc"),
            ydotool_client_bin: PathBuf::from("ydotool"),
            mode: DictationMode::AutoFlush,
            stt_backend: SttBackend::default(),
            tinyasr_model_path: models_dir
                .as_deref()
                .map(|d| d.join("en-es-it-pt.tzf"))
                .unwrap_or_else(|| PathBuf::from("/tmp/tinyasr-en-es-it-pt.tzf")),
            tinyasr_vad_path: models_dir
                .as_deref()
                .map(|d| d.join("silero_vad.onnx"))
                .unwrap_or_else(|| PathBuf::from("/tmp/silero_vad.onnx")),
            tinyasr_lid_path: models_dir
                .as_deref()
                .map(|d| d.join("tinylid.bin"))
                .unwrap_or_else(|| PathBuf::from("/tmp/tinylid.bin")),
            tinyasr_lang: String::from("auto"),
            vad: VadConfig::default(),
        }
    }
}

/// Pure XDG base directory resolution: uses `xdg_value` if non-empty,
/// otherwise `home_value` followed by `home_fallback_suffix`.
fn xdg_dir_from_env(
    xdg_value: Option<&str>,
    home_value: Option<&str>,
    home_fallback_suffix: &str,
) -> Option<PathBuf> {
    if let Some(xdg) = xdg_value.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(xdg));
    }
    home_value
        .filter(|s| !s.is_empty())
        .map(|h| PathBuf::from(h).join(home_fallback_suffix))
}

/// Data base directory for linux-speaker:
/// `$XDG_DATA_HOME/linux-speaker` or `$HOME/.local/share/linux-speaker`.
fn default_data_dir() -> Option<PathBuf> {
    let xdg = std::env::var("XDG_DATA_HOME").ok();
    let home = std::env::var("HOME").ok();
    xdg_dir_from_env(xdg.as_deref(), home.as_deref(), ".local/share")
        .map(|d| d.join("linux-speaker"))
}

/// Default directory for local STT models.
fn default_models_dir() -> Option<PathBuf> {
    default_data_dir().map(|d| d.join("models"))
}

/// Expands the `~/` prefix to `$HOME/` if `home` is set.
fn expand_tilde(path: &str, home: Option<&str>) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(h) = home.filter(|s| !s.is_empty()) {
            return PathBuf::from(h).join(rest);
        }
    }
    PathBuf::from(path)
}

/// Standard configuration file path:
/// `$XDG_CONFIG_HOME/linux-speaker/config.toml` or `$HOME/.config/linux-speaker/config.toml`.
pub fn default_config_path() -> Option<PathBuf> {
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    xdg_dir_from_env(xdg.as_deref(), home.as_deref(), ".config")
        .map(|d| d.join("linux-speaker").join("config.toml"))
}

/// Loads configuration from `path` (or from [`default_config_path`] if `None`).
/// If the file does not exist (or is unreadable) returns `Config::default()`;
/// any parsing warnings are logged to stderr.
pub fn load_config(path: Option<&Path>) -> Config {
    let resolved = match path {
        Some(p) => p.to_path_buf(),
        None => match default_config_path() {
            Some(p) => p,
            None => return Config::default(),
        },
    };
    let content = match std::fs::read_to_string(&resolved) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
        Err(e) => {
            eprintln!("config: failed to read {}: {e}; using defaults", resolved.display());
            return Config::default();
        }
    };
    let (cfg, warnings) = parse_config_str(&content);
    for w in &warnings {
        eprintln!("config: warning: {w}");
    }
    cfg
}

/// Updates (or adds if missing) the key `key` with the raw TOML value
/// `raw_value` (written verbatim, without extra quotes), preserving
/// comments, order and all other lines of the TOML file.
pub fn set_config_raw_in_toml(content: &str, key: &str, raw_value: &str) -> String {
    let replacement = format!("{key} = {raw_value}");
    let mut updated = false;
    let mut lines: Vec<String> = Vec::new();

    for raw in content.lines() {
        let trimmed = raw.trim();
        let is_target = !trimmed.starts_with('#')
            && !trimmed.starts_with('[')
            && trimmed
                .split_once('=')
                .map(|(k, _)| k.trim() == key)
                .unwrap_or(false);
        if is_target {
            if !updated {
                lines.push(replacement.clone());
                updated = true;
            }
        } else {
            lines.push(raw.to_string());
        }
    }

    if !updated {
        // If there are [section] headers, insert the key before the first
        // section so it stays at the flat top level of the TOML file.
        let insert_pos = lines.iter().position(|l| l.trim().starts_with('['));
        match insert_pos {
            Some(pos) => lines.insert(pos, replacement),
            None => lines.push(replacement),
        }
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Updates (or adds if missing) a string key `key = "value"`
/// preserving comments, order and all other lines of the TOML file.
#[cfg(test)]
pub fn set_config_key_in_toml(content: &str, key: &str, value: &str) -> String {
    set_config_raw_in_toml(content, key, &format!("\"{value}\""))
}

/// Persists a raw TOML value (string, integer, float, ...) to the
/// configuration file without altering other settings.
pub fn save_config_raw(path: Option<&Path>, key: &str, raw_value: &str) -> Result<(), String> {
    let resolved = match path {
        Some(p) => p.to_path_buf(),
        None => default_config_path()
            .ok_or_else(|| "failed to determine the config.toml path".to_string())?,
    };
    let existing = match std::fs::read_to_string(&resolved) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(format!(
                "failed to read {}: {e}",
                resolved.display()
            ));
        }
    };
    if let Some(parent) = resolved.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let updated = set_config_raw_in_toml(&existing, key, raw_value);
    std::fs::write(&resolved, updated)
        .map_err(|e| format!("failed to write {}: {e}", resolved.display()))
}

/// Saves `tinyasr_lang` to the configuration file without altering other settings.
pub fn save_tinyasr_lang(path: Option<&Path>, lang: &str) -> Result<(), String> {
    save_config_raw(path, "tinyasr_lang", &format!("\"{lang}\""))
}

/// Removes the inline comment `# ...` from a line, respecting quotes.
fn strip_inline_comment(line: &str) -> &str {
    let mut in_quote = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quote = !in_quote,
            '#' if !in_quote => return line[..i].trim_end(),
            _ => {}
        }
    }
    line
}

/// Strips outer double quotes from a string value, if present.
fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
        .trim()
}

/// Checks that `target` is within `range`; otherwise restores
/// `default` and adds a readable warning.
fn check_range<T: PartialOrd + std::fmt::Display + Copy>(
    name: &str,
    target: &mut T,
    range: std::ops::RangeInclusive<T>,
    default: T,
    warnings: &mut Vec<String>,
) {
    if !range.contains(target) {
        warnings.push(format!(
            "{name} = {target} out of range {}..={}; using default {default}",
            range.start(),
            range.end()
        ));
        *target = default;
    }
}

/// Parses a generic `FromStr` field; on error leaves `target` unchanged and adds a warning.
fn parse_field<T>(key: &str, value: &str, target: &mut T, warnings: &mut Vec<String>)
where
    T: std::str::FromStr + std::fmt::Display,
    T::Err: std::fmt::Display,
{
    match value.parse::<T>() {
        Ok(v) => *target = v,
        Err(e) => warnings.push(format!("{key} = '{value}' invalid: {e}; using default {target}")),
    }
}

/// Parses a non-empty path with `~/` expansion; on an empty string leaves the default.
fn parse_path_field(
    key: &str,
    value: &str,
    home: Option<&str>,
    target: &mut PathBuf,
    warnings: &mut Vec<String>,
) {
    if value.is_empty() {
        warnings.push(format!("{key} empty; using default {}", target.display()));
    } else {
        *target = expand_tilde(value, home);
    }
}

/// Applies range constraints to `VadConfig` (docs/design/auto-flush.md section 3):
/// each violation restores the field default and adds a warning.
fn validate_and_fix(vad: &mut VadConfig, warnings: &mut Vec<String>) {
    let default = VadConfig::default();
    check_range("frame_ms", &mut vad.frame_ms, 10..=100, default.frame_ms, warnings);
    check_range(
        "min_speech_rms",
        &mut vad.min_speech_rms,
        0.0001..=0.5,
        default.min_speech_rms,
        warnings,
    );
    check_range(
        "noise_floor_alpha",
        &mut vad.noise_floor_alpha,
        0.001..=0.5,
        default.noise_floor_alpha,
        warnings,
    );
    if vad.max_queue_segments < 1 {
        warnings.push(format!(
            "max_queue_segments = {} < 1; using default {}",
            vad.max_queue_segments, default.max_queue_segments
        ));
        vad.max_queue_segments = default.max_queue_segments;
    }
    if vad.stop_snr_ratio > vad.start_snr_ratio {
        warnings.push(format!(
            "stop_snr_ratio ({}) > start_snr_ratio ({}); restoring both defaults",
            vad.stop_snr_ratio, vad.start_snr_ratio
        ));
        vad.start_snr_ratio = default.start_snr_ratio;
        vad.stop_snr_ratio = default.stop_snr_ratio;
    }
    if vad.min_speech_ms >= vad.max_segment_ms {
        warnings.push(format!(
            "min_speech_ms ({}) >= max_segment_ms ({}); restoring both defaults",
            vad.min_speech_ms, vad.max_segment_ms
        ));
        vad.min_speech_ms = default.min_speech_ms;
        vad.max_segment_ms = default.max_segment_ms;
    }
    if vad.smart_cut_window_ms > vad.max_segment_ms / 2 {
        let fallback = default.smart_cut_window_ms.min(vad.max_segment_ms / 2);
        warnings.push(format!(
            "smart_cut_window_ms ({}) > max_segment_ms/2 ({}); using {}",
            vad.smart_cut_window_ms,
            vad.max_segment_ms / 2,
            fallback
        ));
        vad.smart_cut_window_ms = fallback;
    }
}

/// Flat zero-dependency parser for `config.toml` (docs/design/auto-flush.md section 3).
/// Starts from `Config::default()`, parses `key = value` lines ignoring blank
/// lines, `# ...` comments (including inline) and `[...]` headers. Unknown keys
/// or unparseable/out-of-range values keep the default and produce a warning.
pub fn parse_config_str(content: &str) -> (Config, Vec<String>) {
    let home = std::env::var("HOME").ok();
    parse_config_str_with_home(content, home.as_deref())
}

/// Pure, deterministic variant of `parse_config_str` (does not read `HOME` from the environment).
pub fn parse_config_str_with_home(content: &str, home: Option<&str>) -> (Config, Vec<String>) {
    let mut cfg = Config::default();
    let mut warnings = Vec::new();

    for (idx, raw) in content.lines().enumerate() {
        let line = strip_inline_comment(raw.trim());
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            continue; // [section] headers tolerated and ignored
        }
        let Some((key, value)) = line.split_once('=') else {
            warnings.push(format!("line {}: '{raw}' is not a key = value pair; ignored", idx + 1));
            continue;
        };
        let key = key.trim();
        let value = unquote(value.trim());

        match key {
            "mode" => match value.to_ascii_lowercase().as_str() {
                "auto_flush" | "autoflush" => cfg.mode = DictationMode::AutoFlush,
                "batch" => cfg.mode = DictationMode::Batch,
                other => warnings.push(format!(
                    "mode = '{other}' invalid (expected 'auto_flush' | 'batch'); using default 'auto_flush'"
                )),
            },
            "stt_backend" => match value.to_ascii_lowercase().as_str() {
                "parakeet" => cfg.stt_backend = SttBackend::Parakeet,
                "tinyasr" => cfg.stt_backend = SttBackend::TinyAsr,
                other => warnings.push(format!(
                    "stt_backend = '{other}' invalid (expected 'parakeet' | 'tinyasr'); using default {:?}",
                    cfg.stt_backend
                )),
            },
            "inserter_backend" => match value.to_ascii_lowercase().as_str() {
                "auto" => cfg.inserter_backend = InserterBackend::Auto,
                "dotool" => cfg.inserter_backend = InserterBackend::Dotool,
                "ydotool" => cfg.inserter_backend = InserterBackend::Ydotool,
                other => warnings.push(format!(
                    "inserter_backend = '{other}' invalid (expected 'auto' | 'dotool' | 'ydotool'); using default 'auto'"
                )),
            },
            "dotool_client_bin" => {
                parse_path_field(key, value, home, &mut cfg.dotool_client_bin, &mut warnings)
            }
            "ydotool_client_bin" => {
                parse_path_field(key, value, home, &mut cfg.ydotool_client_bin, &mut warnings)
            }
            "tinyasr_model_path" => {
                parse_path_field(key, value, home, &mut cfg.tinyasr_model_path, &mut warnings)
            }
            "tinyasr_vad_path" => {
                parse_path_field(key, value, home, &mut cfg.tinyasr_vad_path, &mut warnings)
            }
            "tinyasr_lid_path" => {
                parse_path_field(key, value, home, &mut cfg.tinyasr_lid_path, &mut warnings)
            }
            "tinyasr_lang" => {
                if value.is_empty() {
                    warnings.push(format!(
                        "tinyasr_lang empty; using default '{}'",
                        cfg.tinyasr_lang
                    ));
                } else {
                    cfg.tinyasr_lang = value.to_string();
                }
            }
            "hotkey_code" => parse_field(key, value, &mut cfg.hotkey_code, &mut warnings),
            "threads" => parse_field(key, value, &mut cfg.threads, &mut warnings),
            "sample_rate" => match value.parse::<u32>() {
                Ok(v) if v > 0 => cfg.sample_rate = v,
                Ok(_) => warnings.push(format!("sample_rate = {value} out of range (> 0); using default {}", cfg.sample_rate)),
                Err(e) => warnings.push(format!("sample_rate = '{value}' invalid: {e}; using default {}", cfg.sample_rate)),
            },
            "frame_ms" => parse_field(key, value, &mut cfg.vad.frame_ms, &mut warnings),
            "silence_flush_ms" => parse_field(key, value, &mut cfg.vad.silence_flush_ms, &mut warnings),
            "min_speech_ms" => parse_field(key, value, &mut cfg.vad.min_speech_ms, &mut warnings),
            "max_segment_ms" => parse_field(key, value, &mut cfg.vad.max_segment_ms, &mut warnings),
            "smart_cut_window_ms" => parse_field(key, value, &mut cfg.vad.smart_cut_window_ms, &mut warnings),
            "pre_roll_ms" => parse_field(key, value, &mut cfg.vad.pre_roll_ms, &mut warnings),
            "post_roll_ms" => parse_field(key, value, &mut cfg.vad.post_roll_ms, &mut warnings),
            "max_queue_segments" => parse_field(key, value, &mut cfg.vad.max_queue_segments, &mut warnings),
            "min_speech_rms" => parse_field(key, value, &mut cfg.vad.min_speech_rms, &mut warnings),
            "noise_floor_alpha" => parse_field(key, value, &mut cfg.vad.noise_floor_alpha, &mut warnings),
            "start_snr_ratio" => parse_field(key, value, &mut cfg.vad.start_snr_ratio, &mut warnings),
            "stop_snr_ratio" => parse_field(key, value, &mut cfg.vad.stop_snr_ratio, &mut warnings),
            "adaptive_vad" | "vad_debug" => {
                let parsed = match value {
                    "true" => true,
                    "false" => false,
                    other => {
                        warnings.push(format!("{key} = '{other}' is not a boolean (expected true/false); using default"));
                        continue;
                    }
                };
                if key == "adaptive_vad" {
                    cfg.vad.adaptive_vad = parsed;
                } else {
                    cfg.vad.vad_debug = parsed;
                }
            }
            other => warnings.push(format!("unknown key '{other}'; ignored")),
        }
    }

    validate_and_fix(&mut cfg.vad, &mut warnings);
    (cfg, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_valori_attesi() {
        let cfg = Config::default();
        assert_eq!(cfg.hotkey_code, 70);
        assert_eq!(
            cfg.parakeet_bin,
            PathBuf::from("/opt/WhisperCpp/whisper.cpp/build/bin/parakeet-cli")
        );
        assert_eq!(
            cfg.model_path,
            PathBuf::from("/opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin")
        );
        assert_eq!(cfg.threads, 8);
        assert_eq!(cfg.audio_tmp_path, PathBuf::from("/tmp/linux-speaker.wav"));
        assert_eq!(cfg.sample_rate, 16000);
        assert_eq!(cfg.dotool_client_bin, PathBuf::from("dotoolc"));
        assert_eq!(cfg.mode, DictationMode::AutoFlush);
        assert_eq!(cfg.vad, VadConfig::default());
    }

    #[test]
    fn default_vad_valori_attesi() {
        let vad = VadConfig::default();
        assert_eq!(vad.frame_ms, 20);
        assert_eq!(vad.silence_flush_ms, 900);
        assert_eq!(vad.min_speech_ms, 400);
        assert_eq!(vad.max_segment_ms, 20000);
        assert_eq!(vad.smart_cut_window_ms, 2000);
        assert_eq!(vad.pre_roll_ms, 300);
        assert_eq!(vad.post_roll_ms, 250);
        assert_eq!(vad.min_speech_rms, 0.012);
        assert!(vad.adaptive_vad);
        assert_eq!(vad.noise_floor_alpha, 0.05);
        assert_eq!(vad.start_snr_ratio, 2.5);
        assert_eq!(vad.stop_snr_ratio, 1.6);
        assert_eq!(vad.max_queue_segments, 8);
        assert!(!vad.vad_debug);
    }

    #[test]
    fn parse_completo_con_commenti_virgolette_sezioni() {
        let toml = r#"
# complete test file
mode = "batch"

[vad]
frame_ms = 30          # inline comment
silence_flush_ms = 500
min_speech_ms = 300
max_segment_ms = 10000
smart_cut_window_ms = 1500
pre_roll_ms = 200
post_roll_ms = 100
min_speech_rms = 0.02
adaptive_vad = false
noise_floor_alpha = 0.1
start_snr_ratio = 3.0
stop_snr_ratio = 2.0
max_queue_segments = 4
vad_debug = true
hotkey_code = 95
threads = 4
sample_rate = 48000
"#;
        let (cfg, warnings) = parse_config_str(toml);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(cfg.mode, DictationMode::Batch);
        assert_eq!(cfg.vad.frame_ms, 30);
        assert_eq!(cfg.vad.silence_flush_ms, 500);
        assert_eq!(cfg.vad.min_speech_ms, 300);
        assert_eq!(cfg.vad.max_segment_ms, 10000);
        assert_eq!(cfg.vad.smart_cut_window_ms, 1500);
        assert_eq!(cfg.vad.pre_roll_ms, 200);
        assert_eq!(cfg.vad.post_roll_ms, 100);
        assert_eq!(cfg.vad.min_speech_rms, 0.02);
        assert!(!cfg.vad.adaptive_vad);
        assert_eq!(cfg.vad.noise_floor_alpha, 0.1);
        assert_eq!(cfg.vad.start_snr_ratio, 3.0);
        assert_eq!(cfg.vad.stop_snr_ratio, 2.0);
        assert_eq!(cfg.vad.max_queue_segments, 4);
        assert!(cfg.vad.vad_debug);
        assert_eq!(cfg.hotkey_code, 95);
        assert_eq!(cfg.threads, 4);
        assert_eq!(cfg.sample_rate, 48000);
    }

    #[test]
    fn parse_parziale_con_default_inalterati() {
        let toml = "mode = \"auto_flush\"\nsilence_flush_ms = 1200\n";
        let (cfg, warnings) = parse_config_str(toml);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(cfg.mode, DictationMode::AutoFlush);
        assert_eq!(cfg.vad.silence_flush_ms, 1200);
        assert_eq!(cfg.vad.min_speech_ms, 400); // default
        assert_eq!(cfg.hotkey_code, 70); // default
    }

    #[test]
    fn parse_chiave_sconosciuta_e_valore_malformato_generano_warning() {
        let toml = "chiave_futura = 1\nframe_ms = 45\nthreads = \"abc\"\nsample_rate = 0\n";
        let (cfg, warnings) = parse_config_str(toml);
        assert_eq!(warnings.len(), 3, "expected warnings: {warnings:?}");
        assert_eq!(cfg.vad.frame_ms, 45); // valid field still applied
        assert_eq!(cfg.threads, 8); // default kept
        assert_eq!(cfg.sample_rate, 16000); // default kept
        assert!(warnings.iter().any(|w| w.contains("chiave_futura")));
        assert!(warnings.iter().any(|w| w.contains("threads")));
        assert!(warnings.iter().any(|w| w.contains("sample_rate")));
    }

    #[test]
    fn parse_mode_fuori_valori_warning() {
        let (cfg, warnings) = parse_config_str("mode = \"turbo\"\n");
        assert_eq!(cfg.mode, DictationMode::AutoFlush);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("mode"));
    }

    #[test]
    fn validazione_frame_ms_zero_ripristina_default() {
        let (cfg, warnings) = parse_config_str("frame_ms = 0\n");
        assert_eq!(cfg.vad.frame_ms, 20);
        assert!(!warnings.is_empty());
        assert!(warnings.iter().any(|w| w.contains("frame_ms")));
    }

    #[test]
    fn validazione_stop_snr_maggiore_di_start_ripristina_default() {
        let (cfg, warnings) = parse_config_str("start_snr_ratio = 1.2\nstop_snr_ratio = 3.0\n");
        assert_eq!(cfg.vad.start_snr_ratio, 2.5);
        assert_eq!(cfg.vad.stop_snr_ratio, 1.6);
        assert!(warnings.iter().any(|w| w.contains("snr")));
    }

    #[test]
    fn validazione_min_speech_ge_max_segment_ripristina_default() {
        let (cfg, warnings) = parse_config_str("min_speech_ms = 25000\nmax_segment_ms = 20000\n");
        assert_eq!(cfg.vad.min_speech_ms, 400);
        assert_eq!(cfg.vad.max_segment_ms, 20000);
        assert!(warnings.iter().any(|w| w.contains("min_speech_ms")));
    }

    #[test]
    fn validazione_smart_cut_oltre_meta_max_segment() {
        let (cfg, warnings) = parse_config_str("max_segment_ms = 4000\nsmart_cut_window_ms = 3000\n");
        assert_eq!(cfg.vad.smart_cut_window_ms, 2000); // default
        assert_eq!(cfg.vad.max_segment_ms, 4000); // still valid (< 2 * default window? no: 2000 <= 2000 ok)
        assert!(warnings.iter().any(|w| w.contains("smart_cut_window_ms")));
    }

    #[test]
    fn validazione_rms_e_alpha_e_coda() {
        let (cfg, warnings) = parse_config_str(
            "min_speech_rms = 0.9\nnoise_floor_alpha = 0.0\nmax_queue_segments = 0\n",
        );
        assert_eq!(cfg.vad.min_speech_rms, 0.012);
        assert_eq!(cfg.vad.noise_floor_alpha, 0.05);
        assert_eq!(cfg.vad.max_queue_segments, 8);
        assert_eq!(warnings.len(), 3);
    }

    #[test]
    fn load_config_file_inesistente_restituisce_default() {
        let cfg = load_config(Some(std::path::Path::new("/tmp/assolutamente-inesistente-12345/config.toml")));
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn load_config_file_esistente_parsing_ok() {
        let dir = std::env::temp_dir().join("linux-speaker-test-config");
        std::fs::create_dir_all(&dir).expect("create dir");
        let path = dir.join("config.toml");
        std::fs::write(&path, "mode = \"batch\"\nsilence_flush_ms = 700\n").expect("write");
        let cfg = load_config(Some(&path));
        assert_eq!(cfg.mode, DictationMode::Batch);
        assert_eq!(cfg.vad.silence_flush_ms, 700);
        std::fs::remove_file(&path).ok();
        std::fs::remove_dir(&dir).ok();
    }

    #[test]
    fn default_stt_backend_e_tinyasr_valori_attesi() {
        let cfg = Config::default();
        assert_eq!(cfg.stt_backend, SttBackend::default());
        #[cfg(feature = "tinyasr")]
        assert_eq!(cfg.stt_backend, SttBackend::TinyAsr);
        #[cfg(not(feature = "tinyasr"))]
        assert_eq!(cfg.stt_backend, SttBackend::Parakeet);
        assert_eq!(cfg.tinyasr_lang, "auto");
        assert!(cfg.tinyasr_model_path.ends_with("en-es-it-pt.tzf"));
        assert!(cfg.tinyasr_vad_path.ends_with("silero_vad.onnx"));
        assert!(cfg.tinyasr_lid_path.ends_with("tinylid.bin"));
    }

    #[test]
    fn helper_xdg_data_dir_e_expand_tilde() {
        assert_eq!(
            xdg_dir_from_env(Some("/custom/data"), Some("/home/u"), ".local/share"),
            Some(PathBuf::from("/custom/data"))
        );
        assert_eq!(
            xdg_dir_from_env(Some(""), Some("/home/u"), ".local/share"),
            Some(PathBuf::from("/home/u/.local/share"))
        );
        assert_eq!(
            xdg_dir_from_env(None, Some("/home/u"), ".local/share"),
            Some(PathBuf::from("/home/u/.local/share"))
        );
        assert_eq!(xdg_dir_from_env(None, None, ".local/share"), None);

        assert_eq!(
            expand_tilde("~/models/a.tzf", Some("/home/u")),
            PathBuf::from("/home/u/models/a.tzf")
        );
        assert_eq!(
            expand_tilde("~/models/a.tzf", None),
            PathBuf::from("~/models/a.tzf")
        );
        assert_eq!(
            expand_tilde("/abs/path.tzf", Some("/home/u")),
            PathBuf::from("/abs/path.tzf")
        );
    }

    #[test]
    fn parse_stt_backend_tinyasr_e_campi_validi() {
        let toml = r#"
stt_backend = "tinyasr"
tinyasr_lang = "en"
tinyasr_model_path = "/opt/models/custom.tzf"
tinyasr_vad_path = "/opt/models/silero_vad.onnx"
"#;
        let (cfg, warnings) = parse_config_str(toml);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(cfg.stt_backend, SttBackend::TinyAsr);
        assert_eq!(cfg.tinyasr_lang, "en");
        assert_eq!(cfg.tinyasr_model_path, PathBuf::from("/opt/models/custom.tzf"));
        assert_eq!(
            cfg.tinyasr_vad_path,
            PathBuf::from("/opt/models/silero_vad.onnx")
        );
    }

    #[test]
    fn parse_stt_backend_case_insensitive_parakeet() {
        let (cfg, warnings) = parse_config_str("stt_backend = \"TinyASR\"\n");
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(cfg.stt_backend, SttBackend::TinyAsr);

        let (cfg2, warnings2) = parse_config_str("stt_backend = \"Parakeet\"\n");
        assert!(warnings2.is_empty(), "unexpected warnings: {warnings2:?}");
        assert_eq!(cfg2.stt_backend, SttBackend::Parakeet);
    }

    #[test]
    fn parse_stt_backend_invalido_warning_e_default() {
        let (cfg, warnings) = parse_config_str("stt_backend = \"altro\"\n");
        assert_eq!(cfg.stt_backend, SttBackend::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("stt_backend"));
    }

    #[test]
    fn parse_tinyasr_campi_vuoti_warning_e_default() {
        let toml = r#"
tinyasr_lang = ""
tinyasr_model_path = ""
tinyasr_vad_path = ""
tinyasr_lid_path = ""
"#;
        let (cfg, warnings) = parse_config_str(toml);
        let default = Config::default();
        assert_eq!(cfg.tinyasr_lang, "auto");
        assert_eq!(cfg.tinyasr_model_path, default.tinyasr_model_path);
        assert_eq!(cfg.tinyasr_vad_path, default.tinyasr_vad_path);
        assert_eq!(cfg.tinyasr_lid_path, default.tinyasr_lid_path);
        assert_eq!(warnings.len(), 4, "expected warnings: {warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("tinyasr_lang")));
        assert!(warnings.iter().any(|w| w.contains("tinyasr_model_path")));
        assert!(warnings.iter().any(|w| w.contains("tinyasr_vad_path")));
        assert!(warnings.iter().any(|w| w.contains("tinyasr_lid_path")));
    }

    #[test]
    fn parse_tinyasr_path_espande_tilde_con_home() {
        let (cfg, warnings) =
            parse_config_str_with_home("tinyasr_model_path = \"~/m.tzf\"\n", Some("/home/test"));
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(cfg.tinyasr_model_path, PathBuf::from("/home/test/m.tzf"));
    }

    #[test]
    fn set_config_key_in_toml_inserisce_prima_di_sezione() {
        let input = "mode = \"auto_flush\"\n[vad]\nsilence_flush_ms = 800\n";
        let updated = set_config_key_in_toml(input, "tinyasr_lang", "pt");
        assert_eq!(
            updated,
            "mode = \"auto_flush\"\ntinyasr_lang = \"pt\"\n[vad]\nsilence_flush_ms = 800\n"
        );
    }

    #[test]
    fn default_inserter_backend_e_binari() {
        let cfg = Config::default();
        assert_eq!(cfg.inserter_backend, InserterBackend::Auto);
        assert_eq!(cfg.inserter_backend, InserterBackend::default());
        assert_eq!(cfg.ydotool_client_bin, PathBuf::from("ydotool"));
        assert_eq!(cfg.dotool_client_bin, PathBuf::from("dotoolc"));
    }

    #[test]
    fn parse_inserter_backend_valido_case_insensitive() {
        for (input, expected) in [
            ("auto", InserterBackend::Auto),
            ("AUTO", InserterBackend::Auto),
            ("dotool", InserterBackend::Dotool),
            ("Dotool", InserterBackend::Dotool),
            ("ydotool", InserterBackend::Ydotool),
            ("YDOTOOL", InserterBackend::Ydotool),
        ] {
            let toml = format!("inserter_backend = \"{input}\"\n");
            let (cfg, warnings) = parse_config_str(&toml);
            assert!(warnings.is_empty(), "unexpected warnings for '{input}': {warnings:?}");
            assert_eq!(cfg.inserter_backend, expected);
        }
    }

    #[test]
    fn parse_inserter_backend_invalido_warning_e_default() {
        let (cfg, warnings) = parse_config_str("inserter_backend = \"xdotool\"\n");
        assert_eq!(cfg.inserter_backend, InserterBackend::Auto);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("inserter_backend"));
    }

    #[test]
    fn parse_inserter_client_bin_validi_e_vuoti() {
        let toml = r#"
ydotool_client_bin = "/usr/local/bin/ydotool"
dotool_client_bin = "~/bin/dotoolc"
"#;
        let (cfg, warnings) = parse_config_str(toml);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(cfg.ydotool_client_bin, PathBuf::from("/usr/local/bin/ydotool"));
        let expected_dotool = expand_tilde("~/bin/dotoolc", std::env::var("HOME").ok().as_deref());
        assert_eq!(cfg.dotool_client_bin, expected_dotool);

        let toml_empty = "ydotool_client_bin = \"\"\ndotool_client_bin = \"\"\n";
        let (cfg2, warnings2) = parse_config_str(toml_empty);
        assert_eq!(cfg2.ydotool_client_bin, PathBuf::from("ydotool"));
        assert_eq!(cfg2.dotool_client_bin, PathBuf::from("dotoolc"));
        assert_eq!(warnings2.len(), 2, "expected warnings: {warnings2:?}");
        assert!(warnings2.iter().any(|w| w.contains("ydotool_client_bin")));
        assert!(warnings2.iter().any(|w| w.contains("dotool_client_bin")));
    }

    #[test]
    fn set_config_key_in_toml_aggiorna_e_preserva_altre_righe() {
        let input = "# comment\nstt_backend = \"tinyasr\"\ntinyasr_lang = \"auto\"\nsilence_flush_ms = 600\n";
        let out = set_config_key_in_toml(input, "tinyasr_lang", "en");
        assert_eq!(
            out,
            "# comment\nstt_backend = \"tinyasr\"\ntinyasr_lang = \"en\"\nsilence_flush_ms = 600\n"
        );
    }

    #[test]
    fn set_config_key_in_toml_aggiunge_se_assente() {
        let input = "stt_backend = \"tinyasr\"\n";
        let out = set_config_key_in_toml(input, "tinyasr_lang", "es");
        assert_eq!(out, "stt_backend = \"tinyasr\"\ntinyasr_lang = \"es\"\n");
    }

    #[test]
    fn set_config_raw_in_toml_updates_int_and_float() {
        let input = "# vad settings\nsilence_flush_ms = 600\nmin_speech_rms = 0.006\nmode = \"live\"\n";
        let out = set_config_raw_in_toml(input, "silence_flush_ms", "900");
        assert_eq!(
            out,
            "# vad settings\nsilence_flush_ms = 900\nmin_speech_rms = 0.006\nmode = \"live\"\n"
        );
        let out2 = set_config_raw_in_toml(&out, "min_speech_rms", "0.010");
        assert_eq!(
            out2,
            "# vad settings\nsilence_flush_ms = 900\nmin_speech_rms = 0.010\nmode = \"live\"\n"
        );
    }

    #[test]
    fn set_config_raw_in_toml_inserts_missing_key_before_section() {
        let input = "stt_backend = \"tinyasr\"\n\n[vad]\nmin_speech_rms = 0.006\n";
        let out = set_config_raw_in_toml(input, "silence_flush_ms", "600");
        assert_eq!(
            out,
            "stt_backend = \"tinyasr\"\n\nsilence_flush_ms = 600\n[vad]\nmin_speech_rms = 0.006\n"
        );
    }

    #[test]
    fn save_config_raw_creates_dirs_and_writes_temp_file() {
        let tmp = std::env::temp_dir().join("linux-speaker-p1-config-test");
        let _ = std::fs::remove_dir_all(&tmp);
        let path = tmp.join("nested").join("config.toml");
        save_config_raw(Some(&path), "silence_flush_ms", "600").expect("save_config_raw failed");
        let content = std::fs::read_to_string(&path).expect("read temp config failed");
        assert_eq!(content, "silence_flush_ms = 600\n");
        save_config_raw(Some(&path), "mode", "\"batch\"").expect("save_config_raw failed");
        let content2 = std::fs::read_to_string(&path).expect("read temp config failed");
        assert_eq!(content2, "silence_flush_ms = 600\nmode = \"batch\"\n");
        std::fs::remove_dir_all(&tmp).expect("cleanup temp dir failed");
    }
}
