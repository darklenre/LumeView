//! Screen capture, text recognition (OCR) and printing with a page layout.

use crate::{
    app::{dialogs::Dialog, messages::Message, App},
    backend::{self, checked, command, Loaded},
    error::{Error, Result},
    platform, print_layout, text_layer, text_style,
};
use eframe::egui::{self, Vec2};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// Languages installed for Tesseract, from `tesseract --list-langs`.
pub(crate) fn ocr_languages() -> Vec<String> {
    checked(command("tesseract").arg("--list-langs"))
        .map(|out| {
            String::from_utf8_lossy(&out)
                .lines()
                .skip(1)
                .map(str::trim)
                .filter(|l| !l.is_empty() && *l != "osd")
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The text in `image` read by Tesseract in `language`, followed by any QR or barcode that
/// zbarimg decodes.
fn recognize(image: &image::RgbaImage, language: &str) -> Result<String> {
    let input = tempfile::Builder::new().suffix(".png").tempfile()?;
    image
        .save_with_format(input.path(), image::ImageFormat::Png)
        .map_err(|e| Error::Detailed { message: "Write temporary PNG", detail: e.to_string() })?;
    let mut tesseract = command("tesseract");
    tesseract.arg(input.path()).arg("stdout");
    if !language.is_empty() {
        tesseract.args(["-l", language]);
    }
    let text = checked(&mut tesseract).map_err(|e| Error::Detailed {
        message: "Text recognition needs Tesseract.",
        detail: e.to_string(),
    })?;
    let mut text = String::from_utf8_lossy(&text).trim().to_owned();
    if let Ok(codes) = checked(command("zbarimg").args(["-q", "--raw"]).arg(input.path())) {
        let codes = String::from_utf8_lossy(&codes).trim().to_owned();
        if !codes.is_empty() {
            text.push_str(&format!("\n\n— {} —\n{codes}", crate::i18n::t("Codes")));
        }
    }
    Ok(text)
}

impl App {
    /// Takes a screenshot after `delay`, hiding the window first with `hide`, and opens it as a new
    /// image; with `folder`, also saves it there. The app stays usable while the desktop asks.
    pub(crate) fn capture(
        &mut self,
        ctx: &egui::Context,
        interactive: bool,
        delay: f32,
        hide: bool,
        folder: Option<PathBuf>,
    ) {
        if self.background.busy {
            return;
        }
        if hide {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let wait = Duration::from_secs_f32(delay.max(0.0) + if hide { 0.6 } else { 0.0 });
        self.background.jobs.spawn(move || {
            std::thread::sleep(wait);
            let result = (|| {
                let shot = platform::screenshot(interactive)?;
                let saved = match folder {
                    Some(folder) => {
                        let name = format!("capture_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));
                        let dest = folder.join(name);
                        let staged = crate::publish::stage_in(&folder, ".png")?;
                        std::fs::copy(&shot, staged.path())?;
                        crate::publish::publish(staged, &dest, crate::publish::Collision::Refuse)?;
                        Some(dest)
                    }
                    None => None,
                };
                Ok((saved, backend::load(&shot)?))
            })();
            Message::Captured(hide, result)
        });
    }
    pub(crate) fn on_captured(
        &mut self,
        ctx: &egui::Context,
        restore: bool,
        result: Result<(Option<PathBuf>, Loaded)>,
    ) {
        if restore {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        match result {
            Ok((Some(saved), _)) => self.open(saved),
            Ok((None, loaded)) => {
                if self.confirm_abandon(crate::app::dialogs::PendingAction::Paste) {
                    return;
                }
                let (w, h) = loaded.pixels.dimensions();
                self.new_image(ctx, w, h, [0; 4]);
                self.document.image = Some(loaded.pixels);
                self.view.pan = Vec2::ZERO;
                self.update_texture(ctx);
            }
            Err(error) => self.fail(error),
        }
    }
    /// Reads the text of the image, or of the selection, in the background.
    pub(crate) fn recognize_text(&mut self, language: String) {
        let Some(image) = self.document.image.clone().filter(|_| !self.background.busy) else {
            return;
        };
        let part = self
            .edits
            .selection
            .map(|c| Arc::new(image::imageops::crop_imm(&*image, c.x, c.y, c.w, c.h).to_image()));
        self.background.busy = true;
        self.background
            .jobs
            .spawn(move || Message::Recognized(recognize(part.as_deref().unwrap_or(&image), &language)));
    }
    pub(crate) fn on_recognized(&mut self, result: Result<String>) {
        self.background.busy = false;
        match result {
            Ok(text) => {
                if let Some(Dialog::Ocr(state)) = &mut self.feedback.dialog {
                    state.text = if text.is_empty() { crate::i18n::t("No text was found.") } else { text };
                }
            }
            Err(error) => self.fail(error),
        }
    }
    /// Prints the image (or the selection), or with `all_pages` every page of the document, each
    /// laid out on a page with a header and a footer. The pages are rendered after the print
    /// dialog, one at a time.
    pub(crate) fn print_with_layout(
        &mut self,
        layout: print_layout::Layout,
        selection: bool,
        all_pages: bool,
        header: String,
        footer: String,
    ) {
        let Some(image) = self.document.image.clone() else {
            return;
        };
        let all_pages = all_pages && self.multipage();
        let image = match self.edits.selection.filter(|_| selection && !all_pages) {
            Some(c) => Arc::new(image::imageops::crop_imm(&*image, c.x, c.y, c.w, c.h).to_image()),
            None => image,
        };
        let (count, current, path) = if all_pages {
            (self.document.pages, self.document.page, self.document.path.clone())
        } else {
            (1, 0, None)
        };
        let placeholders = self.text_placeholders();
        let mut labels: Option<(Option<image::RgbaImage>, Option<image::RgbaImage>)> = None;
        let render = move |n: usize| -> Result<image::RgbaImage> {
            let (header, footer) = labels.get_or_insert_with(|| {
                let font = text_layer::fonts().into_iter().find_map(|(_, path)| {
                    std::fs::read(path).ok().and_then(|b| ab_glyph::FontArc::try_from_vec(b).ok())
                });
                let size = layout.dpi / 72.0 * 10.0;
                let label = |text: &str| -> Option<image::RgbaImage> {
                    let text = text_style::expand(text.trim(), &placeholders);
                    (!text.is_empty()).then_some(())?;
                    text_layer::raster_styled(
                        font.as_ref()?,
                        &text,
                        size,
                        [40, 40, 40],
                        &text_style::Style::default(),
                    )
                    .ok()
                    .flatten()
                };
                (label(&header), label(&footer))
            });
            let source = match &path {
                Some(path) if n != current => backend::load_magick_page(path, None, n)?.pixels,
                _ => image.clone(),
            };
            Ok(print_layout::render(&source, &layout, header.as_ref(), footer.as_ref()))
        };
        let reporter = self.background.jobs.sender();
        platform::print(
            platform::PrintPages { count, render: Box::new(render) },
            self.display_name(),
            move |result| reporter.send(Message::Printed(result)),
        );
    }
}
