//! Lossless JPEG operations through jpegtran: rotation and flipping, rotation by the EXIF
//! orientation, optimisation, progressive scans, grey levels, metadata removal and the JFIF
//! density. The compressed image data is transformed, never decoded and re-encoded.

use crate::{
    backend::{checked, command, jpeg_info},
    error::{Error, Result},
    jpeg_meta,
    publish::{self, Collision},
};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transform {
    #[default]
    None,
    Rotate90,
    Rotate180,
    Rotate270,
    FlipHorizontal,
    FlipVertical,
    /// Turn the image upright as its EXIF orientation says, then reset the orientation to 1.
    Auto,
}

/// The lossless operations applied in one pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lossless {
    pub transform: Transform,
    /// Optimise the Huffman tables: a smaller file with the same pixels.
    pub optimize: bool,
    pub progressive: bool,
    pub grayscale: bool,
    /// Remove every metadata segment (EXIF, comments, ICC profile).
    pub strip: bool,
    /// Drop the partial edge blocks that cannot be transformed instead of refusing.
    pub trim: bool,
    /// Dots per inch written in the JFIF header.
    pub dpi: Option<u16>,
}

impl Default for Lossless {
    fn default() -> Self {
        Self {
            transform: Transform::None,
            optimize: true,
            progressive: false,
            grayscale: false,
            strip: false,
            trim: false,
            dpi: None,
        }
    }
}

/// The jpegtran arguments for `op` on a file whose EXIF orientation is `orientation`.
pub fn arguments(op: &Lossless, orientation: u32) -> Vec<&'static str> {
    let mut args = vec!["-copy", if op.strip { "none" } else { "all" }];
    let transform: &[&'static str] = match op.transform {
        Transform::None => &[],
        Transform::Rotate90 => &["-rotate", "90"],
        Transform::Rotate180 => &["-rotate", "180"],
        Transform::Rotate270 => &["-rotate", "270"],
        Transform::FlipHorizontal => &["-flip", "horizontal"],
        Transform::FlipVertical => &["-flip", "vertical"],
        Transform::Auto => match orientation {
            2 => &["-flip", "horizontal"],
            3 => &["-rotate", "180"],
            4 => &["-flip", "vertical"],
            5 => &["-transpose"],
            6 => &["-rotate", "90"],
            7 => &["-transverse"],
            8 => &["-rotate", "270"],
            _ => &[],
        },
    };
    if !transform.is_empty() {
        args.push(if op.trim { "-trim" } else { "-perfect" });
        args.extend_from_slice(transform);
    }
    if op.optimize {
        args.push("-optimize");
    }
    if op.progressive {
        args.push("-progressive");
    }
    if op.grayscale {
        args.push("-grayscale");
    }
    args
}

/// Applies `op` to the JPEG at `path`: over the original with `overwrite`, otherwise to a
/// numbered copy beside it. Returns the written file.
pub fn apply(path: &Path, op: &Lossless, overwrite: bool) -> Result<PathBuf> {
    let original = std::fs::read(path)?;
    let info = jpeg_info(&original)?;
    let parent = path.parent().unwrap_or(Path::new("."));
    let working = publish::stage_in(parent, ".jpg")?;
    checked(
        command("jpegtran")
            .args(arguments(op, info.orientation))
            .arg("-outfile")
            .arg(working.path())
            .arg(path),
    )
    .map_err(|error| Error::Detailed {
        message:
            "The JPEG could not be transformed losslessly; the original was preserved. Try “Trim the edges”.",
        detail: error.to_string(),
    })?;
    let mut bytes = std::fs::read(working.path())?;
    if op.transform == Transform::Auto && info.orientation != 1 && !op.strip {
        if let Some(mut tiff) = jpeg_meta::exif(&bytes) {
            if jpeg_meta::set_orientation(&mut tiff, 1) {
                bytes = jpeg_meta::set_exif(&bytes, &tiff)?;
            }
        }
    }
    if let Some(dpi) = op.dpi {
        bytes = jpeg_meta::set_density(&bytes, dpi)?;
    }
    if std::fs::read(path)? != original {
        return Err(Error::Message("The file was changed by another program. The operation was canceled."));
    }
    let mut staged = publish::stage_in(parent, ".jpg")?;
    std::io::Write::write_all(&mut staged, &bytes)?;
    if overwrite {
        publish::publish(staged, path, Collision::Replace)?;
        Ok(path.to_owned())
    } else {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let extension = path.extension().unwrap_or(std::ffi::OsStr::new("jpg")).to_string_lossy();
        publish::publish_numbered(staged, parent, &stem, "lossless", &extension)
    }
}

/// Writes `bytes`, a changed version of the JPEG at `path`, over it.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut staged = publish::stage_in(path.parent().unwrap_or(Path::new(".")), ".jpg")?;
    std::io::Write::write_all(&mut staged, bytes)?;
    publish::publish(staged, path, Collision::Replace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_follow_the_operations() {
        let op = |transform, trim| Lossless { transform, trim, ..Lossless::default() };
        assert_eq!(
            arguments(&op(Transform::Rotate90, false), 1),
            ["-copy", "all", "-perfect", "-rotate", "90", "-optimize"]
        );
        assert_eq!(
            arguments(&op(Transform::Auto, true), 6),
            ["-copy", "all", "-trim", "-rotate", "90", "-optimize"]
        );
        assert_eq!(arguments(&op(Transform::Auto, false), 1), ["-copy", "all", "-optimize"]);
        assert_eq!(
            arguments(&op(Transform::Auto, false), 7),
            ["-copy", "all", "-perfect", "-transverse", "-optimize"]
        );
        let all = Lossless {
            strip: true,
            progressive: true,
            grayscale: true,
            optimize: false,
            ..Lossless::default()
        };
        assert_eq!(arguments(&all, 1), ["-copy", "none", "-progressive", "-grayscale"]);
    }

    /// Needs jpegtran: `cargo test --bin lumeview lossless_round_trip -- --ignored`.
    #[test]
    #[ignore]
    fn lossless_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.jpg");
        image::RgbImage::from_fn(32, 16, |x, _| image::Rgb([(x * 8) as u8, 0, 0])).save(&path).unwrap();
        let copy = apply(
            &path,
            &Lossless { transform: Transform::Rotate90, dpi: Some(200), ..Lossless::default() },
            false,
        )
        .unwrap();
        assert_ne!(copy, path);
        let info = jpeg_info(&std::fs::read(&copy).unwrap()).unwrap();
        assert_eq!((info.width, info.height), (16, 32));
        apply(&path, &Lossless { progressive: true, ..Lossless::default() }, true).unwrap();
        assert_eq!(jpeg_info(&std::fs::read(&path).unwrap()).unwrap().width, 32);
    }
}
