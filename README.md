# LumeView

A minimalist image viewer and basic image editor written in Rust, inspired by IrfanView. Browse folders quickly, crop wallpapers, make simple edits, read CBZ comics and inspect AI generation metadata. Supports JPEG, PNG, WebP, AVIF, GIF and more.

![LumeView with its default interface](docs/screenshot.jpg)

## Download

LumeView is available for **64-bit Windows**. Choose one of these installation options:

- **Microsoft Store:** [Install LumeView from the Microsoft Store](https://apps.microsoft.com/detail/9n0wr4v1nxkf).
- **EXE installer:** Open the [latest GitHub release](https://github.com/flavw/LumeView/releases/latest), download **LumeView-Setup.exe**, and run it. The installer creates a Start menu shortcut and registers LumeView in **Open with**; your default apps are not changed.
- **Manual ZIP:** Open the [latest GitHub release](https://github.com/flavw/LumeView/releases/latest), download the **Windows x64 ZIP**, extract it, and run **LumeView/lumeview.exe**. Keep the `tools` folder beside the executable. No automatic installer or registry changes are performed; file associations are configured manually.

See the [manual installation instructions](docs/manual-installation.md).

## Features

- Fast folder navigation, animated GIF playback and support for common image formats, SVG and CBZ comics.
- Fullscreen viewing, slideshows, seven zoom modes and cursor-centered zoom.
- Folder order by name, date modified, date taken, size or extension, ascending or descending; recent and recently saved files; go to an image number or filter the folder with wildcards (Shift+T); lock the zoom (Shift+L) or keep the scroll position (Ctrl+Shift+K) between images; fit the window to the image, once or for every image; watch a folder (with its subfolders) and show new images as they arrive or only add them to the list.
- Histogram window (Shift+H) of the image or selection; compare two images side by side with synchronized zoom and scrolling, a difference view and the previous or next image of the folder; step through a paused animation (G, then Page Up / Page Down) and extract its frames; copy and paste colors in color controls.
- Wallpaper cropping with preset or custom aspect ratios, anchored canvas resizing, and lossless JPEG cropping and rotation.
- Selections: rectangle, ellipse or freehand (the outline follows the selection when it is moved or resized), thirds / quarters / golden-section guides, inverted selection, numeric selection in pixels, centimetres or inches with standard sizes, maximize and center, restore the last one; cut, cut outside, paste into the selection or beside the image, remove or insert strips, auto crop borders, crop to the visible area, save the selection as a file, and a fixed grid over the image.
- Geometry: fine rotation with a preview and straightening by drawing a line, skew, frames of up to four flat, raised or sunken layers, rounded corners and circle, hexagon, star or heart shapes, drop shadows, tiled images, new empty images, canvas growth filled with a blurred copy of the image, image tiles exported to separate files, and resizing in pixels, percent, centimetres or inches with presets, a choice of resampling filter and optional sharpening.
- Text (Ctrl+T, at the selection): bold, italic, underline, strikethrough, alignment, opacity, outline, a box or speech-bubble background, rotation, captions in a band above or below the image, and placeholders for the file name, folder, size, date taken, date and time. Watermark images in any corner, edge or the centre with size and opacity, and highlighting an area with a translucent color.
- Basic editing in Paint dialog: brush, fill, clone stamp, spot healing, Remove, shapes, arrows and floating text, with undo/redo.
- Effects dialog with a before and after preview: color corrections (brightness, contrast, gamma, saturation, color balance), tone curves per channel over the histogram, automatic color adjustment, negative and channel operations, color replacement and reduction with dithering, transparency, sharpen, blur, median noise reduction, red-eye reduction and artistic filters (emboss, edge detection, oil paint, pixelize, stained glass, tilt-shift and more). With a selection, effects apply inside it.
- Saving in JPEG, PNG, WebP, JPEG XL, AVIF, GIF, TIFF, BMP, ICO, TGA, PPM, JPEG 2000 and PDF, with progressive JPEG, full chroma and a largest file size, PNG compression and interlacing, a transparent color for GIF and PNG, TIFF compression, grayscale, and the original file date kept on request; named save profiles, the estimated JPEG size at the chosen quality and the estimated quality of the original JPEG (also in Image information). On Windows, File → Save with options opens this dialog instead of the system one.
- Multipage TIFF and PDF: page navigation (Ctrl+Page Down / Ctrl+Page Up), page editing (reorder, turn, remove or insert pages, saved over the document or as a new one), page extraction, new documents from a list of images and appending the image as a page. PDF, EPS, PS and AI files open through ImageMagick and Ghostscript; animated WebP and APNG play like GIFs. An image of up to 256 colors can have its palette edited, exported or imported (JASC-PAL), and renaming a file also renames its sidecars (XMP, AAE, JSON, TXT).
- JPEG tools: lossless operations (Shift+J) on the file or the whole folder (rotate, flip, upright by EXIF orientation, optimize, progressive, grayscale, strip metadata, set DPI), the JPEG comment and IPTC fields (with copying from XMP) on the open file or every JPEG of the folder (only the fields filled in), EXIF date and time set, shifted or numbered across the folder, and an EXIF window with links to the GPS position on OpenStreetMap, Google Maps, Bing Maps and GeoHack.
- Batch processing: an editable list of images (folders with subfolders, TXT lists), every save format, output beside the sources or in a folder (optionally recreating their subfolders), existing files numbered, replaced or asked about with Yes / Yes to all / No / No to all, every page of multipage TIFF and PDF files, a log file, named profiles of every option, originals to the recycle bin, original dates, resizing by size, percent, long or short side or megapixels, edits on every image (auto colors, color corrections, black and white, negative, sharpen, auto crop, rotation, flips, frame, watermark, corner text with placeholders), rename patterns with counters, dates and replacements with a preview, several images at once, pause and resume.
- Slideshow options: chosen images or the folder, each image with its own time and text if wanted (lists saved and loaded as TXT, one `path|seconds|text` per line), time per image (+ / − while running), random order, stop at the end, transitions (fade, wipes, blinds, box or random), text with placeholders, music (MP3, AAC/M4A, FLAC, Ogg Vorbis or WAV) that pauses with the slideshow; export as an MP4 video with the same times and the music (ffmpeg), an HTML gallery or contact sheets (JPEG, PNG or PDF pages).
- Screen capture (Ctrl+Shift+A) through the desktop portal on Linux, with a delay, hiding LumeView and saving to a folder; text recognition (OCR) of the image or selection with Tesseract, with QR and barcodes through zbarimg; a Print dialog with paper, orientation, fit, fill, size at a DPI or a scale, margins, centering, header and footer with placeholders, the selection only or every page of a multipage document, and a preview.
- Batch resizing, conversion and renaming; horizontal or vertical panorama creation.
- AI generation metadata inspection and preservation in WebP EXIF, clipboard images and JPEG/PNG/WebP export.
- Customizable shortcuts, dark/light/neon themes, and English, Portuguese, Spanish, French, German, Italian and Japanese interfaces.

![LumeView Paint dialog](docs/screenshot-paint.jpg)

The floppy-disk button beside AI metadata copies the current image to WebP at 80% quality with its generation text in EXIF UserComment. Batch conversion also offers an optional **Preserve AI parameters (EXIF)** checkbox for WebP and JPEG XL and uses the selected batch quality (80% by default). Large prompts and workflows are kept as Unicode text; automatic workflow import by other apps depends on their metadata support. **Save image** also offers **Preserve metadata** for compatible EXIF fields and AI prompts, including PNG text fields when saving as PNG.

**Save image** remembers the last file format and quality preset independently of export preferences. PNG hides the quality selector and keeps the last preset for other formats.

## Quick controls

| Key | Action |
| --- | --- |
| Left / Right | Previous / next image |
| Ctrl+O | Open an image |
| Enter / F / left double-click | Toggle fullscreen; Enter applies an active crop |
| 1–7 | Choose a zoom mode; retained while navigating |
| Ctrl or Alt + mouse wheel | Zoom |
| I | Image information and AI metadata |
| P | Preferences |
| C | Toggle centered / top-left zoom alignment |
| F2 | Rename |
| R | Rotate the view 90° clockwise |
| L | Rotate the view 90° counterclockwise |
| F5 | Reload image and folder |
| Ctrl+S | Save dialog |
| Ctrl+P | Print |
| Q / W / E / X | Export PNG / WebP / JPEG / JPEG XL |
| Page Down / Page Up | Scroll half the visible height down / up; press again at the boundary to change image |
| Enter / Ctrl+Y | Apply the crop |
| Shift+S / Shift+U | Sharpen / auto-adjust colors |
| Ctrl+Shift+N | Negative |
| Shift+C | Create custom selection |
| Ctrl+X | Cut the selection |
| Ctrl+Shift+Y | Auto crop borders |
| Ctrl+Shift+B | Save selection as |
| D | Clear display |
| Shift+N | New image |
| Ctrl+U | Fine rotation |
| Ctrl+D | Add border / frame |
| Ctrl+T | Insert text, at the selection when there is one |
| Shift+T | Go to an image number, or filter the folder (for example `*.jpg`) |
| Shift+L / Ctrl+Shift+K | Lock the zoom / keep the scroll position between images |
| G | Pause the animation; Page Up / Page Down then step frames |
| Shift+H | Histogram |
| Shift+J | Lossless JPEG operations |
| Ctrl+Shift+A | Screen capture |
| Shift+Y | Red-eye reduction in the selection |
| Delete / Shift+Delete | Recycle / permanently delete, with confirmation |
| F1 | All shortcuts |
| F9 | Pause / resume the slideshow (Ctrl+W starts it) |
| F12 | Show / hide Paint dialog |

### Paint dialog controls

Tool shortcuts take priority over viewer shortcuts while Paint dialog is active. Typing in text fields keeps normal text input.

| Key | Tool or action |
| --- | --- |
| B | Brush |
| H | Hand |
| M / V | Select and move |
| C | Crop, with preset or custom aspect ratio and a swap button |
| I | Eyedropper; click its HEX code to copy it |
| J | Last-used spot healing / Remove tool |
| Shift+J | Cycle spot healing / Remove |
| S | Clone stamp; Alt+click sets the source |
| G | Paint bucket |
| T | Floating text |
| U / Shift+U | Last-used shape / cycle rectangle, ellipse, line and arrow |
| Alt+right-drag | Adjust brush, clone stamp, spot healing or Remove size; vertical dragging changes hardness for Brush only |
| Ctrl+Z / Ctrl+J | Undo / redo |
| Ctrl+Enter / Esc | Apply / cancel floating text |

Free cropping starts with the entire image selected. Hold Alt while dragging a crop edge or corner to resize around its center. The About dialog includes a link to the GitHub project.

Hold Shift for horizontal/vertical brush strokes, 45° steps with line/arrow tools, and square/circular shapes. Mouse-wheel image navigation is disabled while Paint dialog is active.

Without modifiers, the mouse wheel navigates images or scrolls vertically in the width-fit reading mode. The default zoom fits large images to the window without enlarging small ones. Selected zoom modes persist between images; width-fit pages start at the top. Left-click and drag creates a freeform selection in zoom modes 2 and 3 outside fullscreen. Automatic restart at the end of a folder is enabled by default; disabling it shows a restart dialog.

## Build from source

Install Rust and your platform's native build tools, then run:

```sh
cargo build --release --bin lumeview
```

The Windows build also needs a resource compiler (`windres` for the GNU toolchain). The shipped Windows release is tested; Linux support is present in the source but has not yet been validated as a release.

JPEG/PNG/WebP viewing uses native libraries. Additional formats such as AVIF and batch conversion use ImageMagick on demand; lossless JPEG operations use jpegtran. These tools are bundled with the Windows installer. For a source build, install them on PATH, place them under `tools/`, or set `LUMEVIEW_MAGICK` and `LUMEVIEW_JPEGTRAN` to their executable paths. They are not required for native-format navigation.

```sh
cargo test --bin lumeview
cargo clippy --bin lumeview -- -D warnings
```

CI runs `cargo fmt --check`, clippy (all targets) and the tests on Linux. On Windows it runs clippy on the `lumeview` binary and builds the tests without running them.

## Install on Arch Linux

`packaging/arch/PKGBUILD` builds the `lumeview-git` package: the binary, a desktop entry registered for the supported image types and CBZ, and icons. ImageMagick and libjpeg-turbo are pulled in as dependencies. From that directory, run `makepkg -si`. File dialogs and printing use xdg-desktop-portal.

## Build the Windows EXE installer

After building the release executable, run `powershell -File installer/build.ps1`. Place the ImageMagick and jpegtran distributions under `tools/` first. The script creates `LumeView-Setup.exe`; `/S` enables silent installation. See [installer exit codes](installer/STORE-INSTALLER.md).

## License and AI assistance

LumeView's own source code and assets are dedicated to the public domain under **CC0 1.0 Universal**. See [LICENSE](LICENSE). Third-party libraries and bundled tools retain their respective licenses; see [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt) and their accompanying notices.

This project was programmed with AI assistance. AI tools were also used to create the cat icon. LumeView is an independent project and is not affiliated with IrfanView.
