//! Plain data about the playing media (tracks, decoder info, events) — the same for
//! the GTK and the Windows mpv wrappers.

#[derive(Debug, Clone)]
pub struct SubtitleTrack {
    pub id: i64,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub external: bool,
}

#[derive(Debug, Clone)]
pub struct AudioTrack {
    pub id: i64,
    pub title: Option<String>,
    pub lang: Option<String>,
    /// 0-based index among audio tracks only — used for ffmpeg -map a:N
    pub audio_index: usize,
}

impl AudioTrack {
    pub fn display_name(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref title) = self.title {
            parts.push(title.clone());
        }
        if let Some(ref lang) = self.lang {
            parts.push(format!("[{}]", lang));
        }
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            parts.join(" ")
        }
    }

    pub fn is_commentary(&self) -> bool {
        let title = self.title.as_deref().unwrap_or("").to_lowercase();
        title.contains("commentary")
            || title.contains("descriptive")
            || title.contains("visually impaired")
            || title.contains("audio description")
    }
}

impl SubtitleTrack {
    pub fn display_name(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref title) = self.title {
            parts.push(title.clone());
        }
        if let Some(ref lang) = self.lang {
            parts.push(lang.clone());
        }
        if self.external {
            parts.push("External".to_string());
        }
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            format!("#{} {}", self.id, parts.join(" · "))
        }
    }
}

#[derive(Debug, Default)]
pub struct MpvEvents {
    pub file_loaded: bool,
    pub eof_reached: bool,
    /// hwdec-current / video-params / video-format / pause changed.
    pub video_info_changed: bool,
    /// Playback (re)started after load or seek — first frame at the new position.
    pub playback_restart: bool,
}

/// Bit depth from an FFmpeg/mpv pixel format name: nv12/nv21/nv16/nv24 → 8,
/// nv20 → 10, p010/p012/p016/p210… → last two digits, yuv420p10(le) → 10,
/// yuv420p → 8. None for an empty name.
pub fn pixel_format_depth(fmt: &str) -> Option<u32> {
    let f = fmt.trim_end_matches("le").trim_end_matches("be");
    if f.is_empty() {
        return None;
    }
    if let Some(rest) = f.strip_prefix("nv") {
        return Some(if rest == "20" { 10 } else { 8 });
    }
    if f.len() == 4 && f.starts_with('p') && f[1..].bytes().all(|b| b.is_ascii_digit()) {
        return f[2..].parse().ok();
    }
    let tail = &f[f.rfind('p').map_or(f.len(), |i| i + 1)..];
    Some(tail.parse().unwrap_or(8))
}

/// Decoder info for the video status bar (see `MpvWrapper::video_info`).
#[derive(Debug, Clone, Default)]
pub struct VideoInfo {
    /// "HEVC", "H264", "AV1", …
    pub codec: String,
    /// Bit depth from the (hw) pixel format, e.g. 8 / 10 / 12
    pub bit_depth: Option<u32>,
    /// "HDR" (PQ), "HLG" or empty
    pub hdr: String,
    pub width: i64,
    pub height: i64,
    pub fps: Option<f64>,
    /// Active hw decoder ("vaapi", "nvdec", …) or None for software decoding
    pub hwdec: Option<String>,
    /// Full decoder description from mpv, e.g. "hevc (hevc)"
    pub decoder: String,
    pub pixelformat: String,
}

impl VideoInfo {
    /// Status bar text: "MKV · HEVC 10-bit HDR · 2160p" (resolution by class: a
    /// 1920×800 scope film is "1080p"). `container` = file extension.
    pub fn summary(&self, container: &str) -> String {
        let mut format = self.codec.clone();
        if let Some(d) = self.bit_depth.filter(|d| *d > 8) {
            format.push_str(&format!(" {}-bit", d));
        }
        if !self.hdr.is_empty() {
            format.push(' ');
            format.push_str(&self.hdr);
        }
        let (w, h) = (self.width, self.height);
        let resolution = if w >= 3800 || h >= 2100 {
            "2160p".to_string()
        } else if w >= 1900 || h >= 1060 {
            "1080p".to_string()
        } else if w >= 1260 || h >= 700 {
            "720p".to_string()
        } else {
            format!("{}p", h)
        };
        let container = container.to_uppercase();
        [container.as_str(), format.trim(), resolution.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Tooltip: decoding, decoder, pixel format, resolution, frame rate.
    pub fn tooltip(&self) -> String {
        let decoder_line = match self.hwdec {
            Some(ref hw) => format!("Hardware ({})", hw),
            None => "Software".to_string(),
        };
        format!(
            "Decoding: {}\nDecoder: {}\nPixel format: {}\nResolution: {}×{}{}",
            decoder_line,
            self.decoder,
            self.pixelformat,
            self.width,
            self.height,
            self.fps.map(|f| format!("\nFrame rate: {:.3} fps", f)).unwrap_or_default()
        )
    }

    /// Badge: "VAAPI" / "D3D11VA" / "SW"
    pub fn badge(&self) -> String {
        self.hwdec.as_deref().unwrap_or("SW").to_uppercase()
    }
}

#[cfg(test)]
mod pixfmt_tests {
    use super::pixel_format_depth as d;

    #[test]
    fn depths() {
        for (f, e) in [("nv12", 8), ("nv21", 8), ("nv20", 10), ("p010", 10), ("p012", 12), ("p016", 16),
                       ("p210", 10), ("yuv420p", 8), ("yuv420p10", 10), ("yuv420p10le", 10),
                       ("yuv444p12be", 12), ("gbrp", 8), ("rgba", 8)] {
            assert_eq!(d(f), Some(e), "{f}");
        }
        assert_eq!(d(""), None);
    }
}
