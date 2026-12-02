//! Anime4K upscaling through mpv user shaders.
//!
//! The shaders (MIT, https://github.com/bloc97/Anime4K) are installed in
//! `shaders/anime4k` next to the executable. The Web UI only picks a mode;
//! the file list is fixed here, so a page can never load an arbitrary file.

use serde::{Deserialize, Serialize};
use std::{convert::TryFrom, path::PathBuf};

pub const SHADER_DIR: &str = "shaders/anime4k";

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Eq, PartialEq)]
#[serde(try_from = "String", into = "String")]
pub enum Anime4kMode {
    Off,
    /// Restore + upscale: most 1080p anime.
    A,
    /// Soft restore + upscale: blurry or noisy sources.
    B,
    /// Denoise + upscale: sources already close to the screen resolution.
    C,
    AFast,
    BFast,
    CFast,
}

const NAMES: [(Anime4kMode, &str); 7] = [
    (Anime4kMode::Off, "off"),
    (Anime4kMode::A, "a"),
    (Anime4kMode::B, "b"),
    (Anime4kMode::C, "c"),
    (Anime4kMode::AFast, "a-fast"),
    (Anime4kMode::BFast, "b-fast"),
    (Anime4kMode::CFast, "c-fast"),
];

impl From<Anime4kMode> for String {
    fn from(mode: Anime4kMode) -> Self {
        NAMES
            .iter()
            .find(|(m, _)| *m == mode)
            .map(|(_, name)| name.to_string())
            .unwrap_or_default()
    }
}

impl TryFrom<String> for Anime4kMode {
    type Error = String;
    fn try_from(name: String) -> Result<Self, Self::Error> {
        NAMES
            .iter()
            .find(|(_, n)| *n == name)
            .map(|(mode, _)| *mode)
            .ok_or_else(|| format!("unknown Anime4K mode: {name}"))
    }
}

impl Anime4kMode {
    /// The official presets ("HQ" for strong GPUs, "fast" for the others).
    pub fn shaders(self) -> &'static [&'static str] {
        match self {
            Self::Off => &[],
            Self::A => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Restore_CNN_VL.glsl",
                "Anime4K_Upscale_CNN_x2_VL.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
            ],
            Self::B => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Restore_CNN_Soft_VL.glsl",
                "Anime4K_Upscale_CNN_x2_VL.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
            ],
            Self::C => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Upscale_Denoise_CNN_x2_VL.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
            ],
            Self::AFast => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Restore_CNN_M.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_S.glsl",
            ],
            Self::BFast => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Restore_CNN_Soft_M.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_S.glsl",
            ],
            Self::CFast => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Upscale_Denoise_CNN_x2_M.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_S.glsl",
            ],
        }
    }

    /// The value for mpv's `glsl-shaders` list (`;` separates on Windows).
    pub fn shader_list(self, dir: &std::path::Path) -> String {
        self.shaders()
            .iter()
            .map(|file| dir.join(file).to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";")
    }
}

/// The shader folder, when every shader of every mode is installed.
pub fn shader_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join(SHADER_DIR);
    let all = [
        Anime4kMode::A,
        Anime4kMode::B,
        Anime4kMode::C,
        Anime4kMode::AFast,
        Anime4kMode::BFast,
        Anime4kMode::CFast,
    ];
    all.iter()
        .flat_map(|mode| mode.shaders())
        .all(|file| dir.join(file).is_file())
        .then_some(dir)
}

pub fn available() -> bool {
    shader_dir().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn modes_parse_from_the_web_ui() {
        assert_eq!(
            serde_json::from_str::<Anime4kMode>("\"a\"").unwrap(),
            Anime4kMode::A
        );
        assert_eq!(
            serde_json::from_str::<Anime4kMode>("\"c-fast\"").unwrap(),
            Anime4kMode::CFast
        );
        assert_eq!(
            serde_json::from_str::<Anime4kMode>("\"off\"").unwrap(),
            Anime4kMode::Off
        );
        assert!(serde_json::from_str::<Anime4kMode>("\"../evil.glsl\"").is_err());
    }

    #[test]
    fn shader_list_uses_the_app_folder() {
        let list = Anime4kMode::C.shader_list(Path::new("X:/app/shaders/anime4k"));
        assert_eq!(list.split(';').count(), 5);
        assert!(list.starts_with("X:/app/shaders/anime4k"));
        assert!(list.contains("Anime4K_Upscale_Denoise_CNN_x2_VL.glsl"));
        assert_eq!(Anime4kMode::Off.shader_list(Path::new("X:/")), "");
    }
}
