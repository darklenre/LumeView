//! The go-to-image dialog.

use super::Outcome;
use crate::{app::App, i18n::t};
use eframe::egui::{self, Key};

/// State of the go-to-image dialog.
pub(crate) struct GoTo {
    /// The typed one-based image number.
    pub(crate) number: String,
    /// Focus the text field on the next frame.
    pub(crate) focus: bool,
}

/// Navigates to the typed image number.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut GoTo) -> Outcome {
    let GoTo { number, focus } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    ui.set_width(340.0);
    ui.label(format!("{}: 1–{}", t("Image number"), app.document.files.len()));
    ui.small(t("Or a filter such as *.jpg or *beach*: the folder shows only the matching images until F5."));
    let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    let response = ui.add(egui::TextEdit::singleline(number).desired_width(140.0));
    if *focus {
        response.request_focus();
        *focus = false;
    }
    let destination = image_number(number, app.document.files.len());
    let filter = number.contains(['*', '?']).then(|| number.trim().to_owned());
    let valid = destination.is_some() || filter.is_some();
    if ui.add_enabled(valid, egui::Button::new(t("Go"))).clicked() || (enter && valid) {
        if let Some(destination) = destination {
            app.navigate(destination as isize - 1 - app.document.index as isize);
            outcome = Outcome::Close;
        } else if let Some(pattern) = filter {
            app.filter_folder(&pattern);
            outcome = Outcome::Close;
        }
    }
    outcome
}

/// The one-based image number typed as `text` when it names one of `len` images.
fn image_number(text: &str, len: usize) -> Option<usize> {
    text.trim().parse::<usize>().ok().filter(|n| *n >= 1 && *n <= len)
}

/// Whether `name` matches the wildcard `pattern` (`*` any run, `?` one character), ignoring case.
pub(crate) fn wildcard(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) =
        (pattern.to_lowercase().chars().collect(), name.to_lowercase().chars().collect());
    let (mut p, mut n, mut star, mut mark) = (0, 0, None, 0);
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            mark = n;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            n = mark;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_number_accepts_only_numbers_in_the_folder() {
        assert_eq!(image_number(" 3 ", 5), Some(3));
        assert_eq!(image_number("1", 1), Some(1));
        assert_eq!(image_number("5", 5), Some(5));
        for text in ["0", "6", "", "-1", "2.0", "x"] {
            assert_eq!(image_number(text, 5), None);
        }
        assert_eq!(image_number("1", 0), None);
    }

    #[test]
    fn wildcards_match_names() {
        assert!(wildcard("*.jpg", "Photo.JPG"));
        assert!(wildcard("*beach*", "2024_beach_01.png"));
        assert!(wildcard("img_??.png", "img_07.png"));
        assert!(!wildcard("img_??.png", "img_007.png"));
        assert!(!wildcard("*.jpg", "photo.jpeg"));
        assert!(wildcard("*", ""));
    }
}
