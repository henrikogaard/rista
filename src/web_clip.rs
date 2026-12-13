//! Local browser handoff. A clip can describe content, never a destination.
use crate::cli::{self, CliError};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::NaiveDateTime;
use serde::Deserialize;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
mod tests;

const MAX_CLIP: usize = 8 * 1024 * 1024;
pub const DATE_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

pub fn is_clip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ristaclip"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    title: String,
    source: String,
    created: String,
    markdown: String,
    images: Vec<Snapshot>,
    omitted: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    alt: String,
    url: String,
    png: Option<String>,
}

pub struct Attachment {
    pub alt: String,
    pub url: Option<String>,
    pub png: Option<Vec<u8>>,
    pub include: bool,
}

pub struct Clip {
    pub title: String,
    pub source: String,
    pub created: NaiveDateTime,
    pub markdown: String,
    pub images: Vec<Attachment>,
    pub omitted: u32,
}

fn invalid_clip() -> CliError {
    CliError::new(
        "Invalid or oversized web clip",
        "Ugyldig eller for stort nettutklipp",
    )
}

fn too_large() -> CliError {
    CliError::new("The note exceeds 2 MiB", "Notatet overskrider 2 MiB")
}

pub fn parse_date(input: &str) -> Result<NaiveDateTime, CliError> {
    NaiveDateTime::parse_from_str(input, DATE_FORMAT).map_err(|_| {
        CliError::new(
            "Use a date like 2026-12-13T10:05:01",
            "Bruk datoformatet 2026-12-13T10:05:01",
        )
    })
}

fn web_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

// Check the IHDR dimensions before asking the PNG decoder to allocate pixels.
fn decode_png(data: &str) -> Option<Vec<u8>> {
    let bytes = STANDARD.decode(data).ok()?;
    if bytes.len() > cli::MAX_NOTE_BYTES || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    if width > 2048 || height > 2048 || width.saturating_mul(height) > 2_000_000 {
        return None;
    }
    resvg::tiny_skia::Pixmap::decode_png(&bytes).ok()?;
    Some(bytes)
}

fn label(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

impl Clip {
    pub fn read(path: &Path) -> Result<Self, CliError> {
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|file| file.take(MAX_CLIP as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| {
                CliError::new(
                    format!("Cannot read web clip: {e}"),
                    format!("Kan ikke lese nettutklippet: {e}"),
                )
            })?;
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self, CliError> {
        if bytes.len() > MAX_CLIP {
            return Err(invalid_clip());
        }
        let data: Envelope = serde_json::from_slice(bytes).map_err(|_| invalid_clip())?;
        if data.images.len() > 8
            || data.markdown.len() > cli::MAX_NOTE_BYTES
            || data.title.len() > 4096
            || data.source.len() > 8192
            || data
                .images
                .iter()
                .any(|image| image.alt.len() > 1024 || image.url.len() > 8192)
        {
            return Err(invalid_clip());
        }
        let images = data
            .images
            .into_iter()
            .map(|image| {
                let png = image.png.as_deref().and_then(decode_png);
                Attachment {
                    alt: image.alt.split_whitespace().collect::<Vec<_>>().join(" "),
                    url: web_url(&image.url),
                    include: png.is_some(),
                    png,
                }
            })
            .collect();
        Ok(Self {
            title: data.title,
            source: data.source,
            created: parse_date(&data.created)?,
            markdown: data.markdown,
            images,
            omitted: data.omitted,
        })
    }

    pub fn save(&self, vault: &Path, folder: &str) -> Result<PathBuf, CliError> {
        if !vault.is_absolute() {
            return Err(CliError::new("Choose a vault first", "Velg et hvelv først"));
        }
        let root = cli::canonical_vault(vault)?;
        if Path::new(folder).components().any(
            |c| !matches!(c, Component::Normal(name) if !name.to_string_lossy().starts_with('.')),
        ) || folder.contains('\\')
        {
            return Err(CliError::new(
                "Use a visible folder inside the vault",
                "Bruk en synlig mappe i hvelvet",
            ));
        }
        let title = self.title.trim();
        if title.is_empty() || title.contains(char::is_control) {
            return Err(CliError::new("Enter a title", "Skriv inn en tittel"));
        }
        let source = web_url(&self.source).ok_or_else(|| {
            CliError::new(
                "Enter an HTTP or HTTPS source without credentials",
                "Oppgi en HTTP- eller HTTPS-kilde uten påloggingsinformasjon",
            )
        })?;
        let dir = root.join(folder);
        let path = dir.join(format!(
            "{}.md",
            crate::inbox::file_stem(title, self.created)
        ));
        cli::validate_destination(&root, &path, false).map_err(|err| {
            if path.is_file() {
                CliError::new(
                    "A clip with this name already exists. Change the title or folder.",
                    "Et utklipp med dette navnet finnes allerede. Endre tittel eller mappe.",
                )
            } else {
                err
            }
        })?;
        let mut assets = Vec::new();
        let mut body = self.markdown.clone();
        for (i, image) in self.images.iter().enumerate() {
            let marker = format!("{{{{image:{}}}}}", i + 1);
            let count = body.matches(&marker).count();
            if count == 0 {
                continue;
            }
            let alt = label(&image.alt);
            let replacement = if let Some(bytes) = image.png.as_ref().filter(|_| image.include) {
                let stem = format!("clip-{}-{}", self.created.format("%Y%m%d-%H%M%S"), i + 1);
                let relative = available_asset(&root, &dir, &stem)?;
                assets.push((dir.join(&relative), bytes.as_slice()));
                format!("![{alt}]({relative})")
            } else if let Some(url) = &image.url {
                format!("[{alt}](<{url}>)")
            } else {
                alt
            };
            if replacement.len().saturating_mul(count) > cli::MAX_NOTE_BYTES {
                return Err(too_large());
            }
            body = body.replace(&marker, &replacement);
            if body.len() > cli::MAX_NOTE_BYTES {
                return Err(too_large());
            }
        }
        if body.contains("{{image:") {
            return Err(CliError::new(
                "Check the image markers",
                "Kontroller bildemarkørene",
            ));
        }
        let note = format!(
            "---\ncreated: {}\ntitle: {}\nsource: {}\n---\n\n# {}\n\n<{source}>\n\n{}\n",
            self.created.format(DATE_FORMAT),
            serde_json::json!(title),
            serde_json::json!(source),
            label(title),
            body
        );
        if note.len() > cli::MAX_NOTE_BYTES {
            return Err(too_large());
        }

        publish(&root, &path, &note, &assets)?;
        Ok(path)
    }
}

// Publish the note last. Never overwrite an existing note or image, even if
// another writer claimed a filename after the preview was checked.
fn publish(
    root: &Path,
    path: &Path,
    note: &str,
    assets: &[(PathBuf, &[u8])],
) -> Result<(), CliError> {
    cli::create_parent_directories(root, path)?;
    let mut written = Vec::new();
    let result = (|| {
        for (asset, bytes) in assets {
            cli::create_parent_directories(root, asset)?;
            cli::create_exclusive(asset, bytes)?;
            written.push((asset, bytes));
        }
        cli::create_exclusive(path, note.as_bytes())
    })();
    if let Err(error) = result {
        let mut incomplete = false;
        for (asset, bytes) in written {
            if cli::validate_destination(root, asset, true).is_err()
                || cli::read_bounded_bytes(asset).as_deref().ok() != Some(*bytes)
                || fs::remove_file(asset).is_err()
            {
                incomplete = true;
            }
        }
        if incomplete {
            return Err(CliError::new(
                format!(
                    "{} Check the assets folder for leftover images.",
                    error.english
                ),
                format!(
                    "{} Se etter gjenværende bilder i assets-mappen.",
                    error.norwegian
                ),
            ));
        }
        return Err(error);
    }
    Ok(())
}

fn available_asset(root: &Path, dir: &Path, stem: &str) -> Result<String, CliError> {
    let mut index = 1;
    loop {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!("-{index}")
        };
        let relative = format!("assets/{stem}{suffix}.png");
        let candidate = dir.join(&relative);
        cli::validate_destination(root, &candidate, true)?;
        if !candidate.exists() {
            return Ok(relative);
        }
        index += 1;
    }
}
