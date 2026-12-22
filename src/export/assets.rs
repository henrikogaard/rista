//! Only embed intentional raster references inside the note's vault (or standalone folder).
use super::{escape, AssetKind, ExportError, Format, Renderer, Review};
use crate::publish::Asset;
use base64::Engine as _;
use image::{ImageDecoder, ImageFormat, ImageReader};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization as _;

pub(super) struct Assets<'a> {
    directory: &'a Path,
    root: &'a Path,
    files: &'a [PathBuf],
    names: Option<HashMap<String, Option<&'a Path>>>,
    read: usize,
}

fn key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

impl<'a> Assets<'a> {
    pub fn new(note: &'a Path, root: Option<&'a Path>, files: &'a [PathBuf]) -> Self {
        let directory = note.parent().unwrap_or(Path::new("."));
        Self {
            directory,
            root: root.unwrap_or(directory),
            files,
            names: None,
            read: 0,
        }
    }

    fn resolve(&mut self, target: &str, wiki: bool) -> Option<PathBuf> {
        let target = target.trim();
        if target.is_empty() || target.starts_with('/') || target.contains(['\\', ':']) {
            return None;
        }
        let base = url::Url::from_directory_path(self.directory).ok()?;
        // A vault on a share may read there, but a note can't name a server.
        let url = base.join(target).ok()?;
        if url.host_str() != base.host_str() {
            return None;
        }
        let local = url.to_file_path().ok()?;
        if !matches!(
            crate::file_preview::extension(&local).as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp"
        ) {
            return None;
        }
        let path = if local.try_exists().ok()? || !wiki {
            local
        } else {
            let candidate = self.root.join(target);
            if candidate.try_exists().ok()? || target.contains('/') {
                candidate
            } else {
                // Only a bare wiki name may fall back to a unique indexed attachment.
                let names = self.names.get_or_insert_with(|| {
                    let mut names = HashMap::new();
                    for file in self.files {
                        if let Some(name) = file.file_name().and_then(|n| n.to_str()) {
                            names
                                .entry(key(name))
                                .and_modify(|entry| *entry = None)
                                .or_insert(Some(file.as_path()));
                        }
                    }
                    names
                });
                names
                    .get(&key(local.file_name()?.to_str()?))?
                    .as_ref()?
                    .to_path_buf()
            }
        };
        let path = path.canonicalize().ok()?;
        let relative = path.strip_prefix(self.root.canonicalize().ok()?).ok()?;
        if relative
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
            || !path.is_file()
        {
            return None;
        }
        Some(path)
    }

    pub fn load(
        &mut self,
        target: &str,
        wiki: bool,
        review: Option<&Review<'_>>,
    ) -> Result<Option<(Vec<u8>, f32, f32)>, ExportError> {
        let Some(path) = self.resolve(target, wiki) else {
            return Ok(None);
        };
        if review.is_some_and(|review| !review.allows_image(&path)) {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        let Ok(file) = std::fs::File::open(path) else {
            return Ok(None);
        };
        if file
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return Ok(None);
        }
        self.read += bytes.len();
        if bytes.len() > 16 * 1024 * 1024 || self.read > 64 * 1024 * 1024 {
            return Err(ExportError::TooLarge);
        }
        Ok(raster(&bytes))
    }
}

// Decode and re-encode a single frame. Never copy EXIF locations, trailing data or active formats.
fn raster(bytes: &[u8]) -> Option<(Vec<u8>, f32, f32)> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
    ) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w.saturating_mul(h) > 24_000_000 {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let (w, h) = (image.width(), image.height());
    if w.max(h) > 2400 {
        image = image.thumbnail(2400, 2400)
    }
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png).ok()?;
    Some((png.into_inner(), w as f32, h as f32))
}

impl Renderer<'_> {
    pub(super) fn image(
        &mut self,
        target: &str,
        alt: &str,
        wiki: bool,
    ) -> Result<String, ExportError> {
        let (label, size) = alt.rsplit_once('|').unwrap_or(("", alt));
        let size = if wiki || alt.contains('|') {
            crate::image_resize::parse_size(size)
        } else {
            None
        };
        let alt = if size.is_some() { label } else { alt };
        let Some((png, mut w, mut h)) = self.assets.load(target, wiki, self.review.as_ref())?
        else {
            if let Some(review) = &mut self.review {
                return Ok(review.omitted_embed(self.style.language));
            }
            let omitted = self
                .style
                .language
                .text("Embed omitted", "Innebygging utelatt");
            let label = if alt.is_empty() {
                String::new()
            } else {
                format!(" — {}", escape(alt))
            };
            return Ok(format!("<em>[{omitted}{label}]</em>"));
        };
        if let Some((width, height)) = size {
            let scale = (width / w).min(height.unwrap_or(f32::MAX) / h);
            w *= scale;
            h *= scale;
        }
        self.picture(&png, alt, w, h, AssetKind::Image)
    }

    pub(super) fn math(&mut self, latex: &str, inline: bool) -> Result<String, ExportError> {
        let Ok(math) = crate::math::render(
            latex,
            self.style.size * crate::math::SCALE,
            2.,
            self.style.foreground,
            inline,
        ) else {
            return Ok(format!("<code>{}</code>", escape(latex)));
        };
        self.picture(
            math.image.bytes(),
            latex,
            math.width,
            math.height,
            AssetKind::Math,
        )
    }

    pub(super) fn picture(
        &mut self,
        bytes: &[u8],
        alt: &str,
        width: f32,
        height: f32,
        kind: AssetKind,
    ) -> Result<String, ExportError> {
        self.bytes += bytes.len();
        if self.bytes > 64 * 1024 * 1024 {
            return Err(ExportError::TooLarge);
        }
        let (page_w, page_h) = self.options.paper.points();
        let margins = self.options.margin_mm * 144. / 25.4;
        let scale = match self.options.format {
            Format::Html => 1.,
            format => {
                // WebKit prints one CSS pixel per point. Word uses 96 dpi.
                let factor = if format == Format::Docx {
                    96. / 72.
                } else {
                    1.
                };
                ((page_w - margins) * factor / width as f64)
                    .min((page_h - margins - 36.) * factor / height as f64)
                    .min(1.)
            }
        };
        let w = ((width as f64 * scale).round() as u32).clamp(1, 16384);
        let h = ((height as f64 * scale).round() as u32).clamp(1, 16384);
        let src = if self.options.format == Format::Docx {
            self.media.push(bytes.to_owned());
            self.media.len().to_string()
        } else {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            )
        };
        let alt = if let Some(review) = &mut self.review {
            // Diagram source can contain comments, local paths and hidden links.
            let label = match kind {
                AssetKind::Diagram => self.style.language.text("Diagram", "Diagram"),
                AssetKind::Image if alt.is_empty() || alt.contains(['/', '\\']) => {
                    self.style.language.text("Image", "Bilde")
                }
                _ => alt,
            };
            review.page.assets.push(Asset {
                label: label.to_owned(),
                bytes: bytes.len(),
                kind,
            });
            label
        } else {
            alt
        };
        let class = if kind == AssetKind::Math {
            r#" class="math""#
        } else {
            ""
        };
        Ok(format!(
            r#"<img{class} alt="{}" width="{w}" height="{h}" src="{src}"/>"#,
            escape(alt)
        ))
    }
}
