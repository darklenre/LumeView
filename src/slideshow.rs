//! Slideshow pieces that need no window: the transitions between slides and the per-image time
//! and text of a slideshow list.

use eframe::egui::{pos2, Rect};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// How a new slide replaces the previous one; every transition reveals the new image from the
/// screen colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Transition {
    #[default]
    Fade,
    WipeRight,
    WipeDown,
    Blinds,
    Box,
    /// A different one of the others for each slide.
    Random,
}

impl Transition {
    pub const ALL: [Transition; 6] = [
        Transition::Fade,
        Transition::WipeRight,
        Transition::WipeDown,
        Transition::Blinds,
        Transition::Box,
        Transition::Random,
    ];
    /// The untranslated name.
    pub fn name(self) -> &'static str {
        match self {
            Transition::Fade => "Fade",
            Transition::WipeRight => "Wipe to the right",
            Transition::WipeDown => "Wipe down",
            Transition::Blinds => "Blinds",
            Transition::Box => "Box from the center",
            Transition::Random => "Random",
        }
    }
    /// The transition to play: itself, or for Random the one that `seed` picks.
    pub fn resolve(self, seed: usize) -> Transition {
        match self {
            Transition::Random => Transition::ALL[seed % (Transition::ALL.len() - 1)],
            other => other,
        }
    }
}

/// The parts of `rect` still covered by the screen colour at `progress` (0 to 1) of a
/// transition; Fade covers all of it and is drawn with a fading alpha instead.
pub fn covered(transition: Transition, rect: Rect, progress: f32) -> Vec<Rect> {
    let p = progress.clamp(0.0, 1.0);
    let (w, h) = (rect.width(), rect.height());
    match transition {
        Transition::Fade | Transition::Random => vec![rect],
        Transition::WipeRight => vec![Rect::from_min_max(pos2(rect.left() + w * p, rect.top()), rect.max)],
        Transition::WipeDown => vec![Rect::from_min_max(pos2(rect.left(), rect.top() + h * p), rect.max)],
        Transition::Blinds => {
            const BANDS: usize = 8;
            let band = h / BANDS as f32;
            (0..BANDS)
                .map(|n| {
                    let top = rect.top() + band * n as f32;
                    Rect::from_min_max(pos2(rect.left(), top + band * p), pos2(rect.right(), top + band))
                })
                .collect()
        }
        Transition::Box => {
            let open = Rect::from_center_size(rect.center(), rect.size() * p);
            vec![
                Rect::from_min_max(rect.min, pos2(rect.right(), open.top())),
                Rect::from_min_max(pos2(rect.left(), open.bottom()), rect.max),
                Rect::from_min_max(pos2(rect.left(), open.top()), pos2(open.left(), open.bottom())),
                Rect::from_min_max(pos2(open.right(), open.top()), pos2(rect.right(), open.bottom())),
            ]
        }
    }
}

/// What one image of a slideshow list sets for itself: its time on screen, and its text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlideNote {
    pub seconds: Option<f32>,
    pub text: String,
}

impl SlideNote {
    pub fn is_empty(&self) -> bool {
        self.seconds.is_none() && self.text.is_empty()
    }
}

/// The images of a slideshow list file and their notes. Each line is a path, optionally
/// followed by `|seconds` and `|text`; empty lines and lines starting with `#` are skipped.
/// Relative paths are relative to `folder`.
pub fn read_list(text: &str, folder: &Path) -> (Vec<PathBuf>, HashMap<PathBuf, SlideNote>) {
    let mut files = Vec::new();
    let mut notes = HashMap::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut parts = line.splitn(3, '|');
        let path = folder.join(parts.next().unwrap_or_default().trim());
        let note = SlideNote {
            seconds: parts
                .next()
                .and_then(|s| s.trim().replace(',', ".").parse().ok())
                .filter(|s: &f32| *s > 0.0),
            text: parts.next().unwrap_or_default().trim().to_owned(),
        };
        if !note.is_empty() {
            notes.insert(path.clone(), note);
        }
        files.push(path);
    }
    (files, notes)
}

/// The slideshow list of `files` with their `notes`, as [`read_list`] reads it.
pub fn write_list(files: &[PathBuf], notes: &HashMap<PathBuf, SlideNote>) -> String {
    files
        .iter()
        .map(|file| match notes.get(file).filter(|n| !n.is_empty()) {
            Some(note) => {
                let seconds = note.seconds.map(|s| s.to_string()).unwrap_or_default();
                format!("{}|{seconds}|{}\n", file.display(), note.text.replace('\n', " "))
            }
            None => format!("{}\n", file.display()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_uncover_the_slide() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let area =
            |rects: Vec<Rect>| rects.iter().map(|r| r.width().max(0.0) * r.height().max(0.0)).sum::<f32>();
        for transition in [Transition::WipeRight, Transition::WipeDown, Transition::Blinds, Transition::Box] {
            assert_eq!(area(covered(transition, rect, 0.0)), 8000.0, "{transition:?}");
            assert!((area(covered(transition, rect, 0.5)) - 4000.0).abs() < 2100.0, "{transition:?}");
            assert_eq!(area(covered(transition, rect, 1.0)), 0.0, "{transition:?}");
        }
        assert_eq!(area(covered(Transition::WipeRight, rect, 0.25)), 6000.0);
        for seed in 0..20 {
            assert_ne!(Transition::Random.resolve(seed), Transition::Random);
        }
    }

    #[test]
    fn slideshow_lists_keep_time_and_text() {
        let folder = Path::new("/photos");
        let text = "# trip\na.jpg\nb.jpg|2.5|At the sea\n/other/c.png||Only text\n\n";
        let (files, notes) = read_list(text, folder);
        assert_eq!(files, [folder.join("a.jpg"), folder.join("b.jpg"), PathBuf::from("/other/c.png")]);
        assert_eq!(notes[&folder.join("b.jpg")], SlideNote { seconds: Some(2.5), text: "At the sea".into() });
        assert_eq!(notes[&PathBuf::from("/other/c.png")].seconds, None);
        assert!(!notes.contains_key(&folder.join("a.jpg")));
        let (again, notes_again) = read_list(&write_list(&files, &notes), Path::new("/"));
        assert_eq!((again, notes_again), (files, notes));
    }
}
