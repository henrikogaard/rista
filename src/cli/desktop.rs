//! Private stdin protocol used by the macOS capture helper. Never interpret a
//! shared URL as a command or a shared path as a file to import.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};

#[cfg(target_os = "macos")]
pub(crate) fn launch_helper() -> bool {
    let Some(contents) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(Path::to_owned))
        .filter(|dir| dir.ends_with("Contents"))
    else {
        return false;
    };
    let helper = contents.join("Helpers/RistaCapture.app");
    helper.is_dir()
        && std::process::Command::new("/usr/bin/open")
            .arg("-g")
            .arg(helper)
            .status()
            .is_ok_and(|status| status.success())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Draft {
    vault: PathBuf,
    note: Option<PathBuf>,
    text: String,
    attachment: Option<String>,
}

pub(crate) fn read_request(input: &mut impl Read) -> Result<Startup, CliError> {
    let mut data = Vec::new();
    input
        .take(MAX_FRAME_BYTES as u64)
        .read_to_end(&mut data)
        .map_err(io_error)?;
    if data.len() >= MAX_FRAME_BYTES {
        return Err(CliError::new(
            "The capture exceeds the 4 MiB transfer limit.",
            "Notatet overskrider overføringsgrensen på 4 MiB.",
        ));
    }
    let draft = serde_json::from_slice(&data)
        .map_err(|_| CliError::new("Invalid desktop capture", "Ugyldig skrivebordsnotat"))?;
    let request = CliRequest {
        command: Command::DesktopCapture(draft),
        origin: RequestOrigin::Terminal,
    };
    // Enforce the IPC limit even when the editor is closed.
    crate::cli_ipc::write_frame(&mut io::sink(), &request)?;
    Ok(Startup::Headless(request))
}

impl Draft {
    pub(super) fn destination(&self, now: NaiveDateTime) -> Result<(PathBuf, PathBuf), CliError> {
        let root = canonical_vault(&self.vault)?;
        if root != self.vault {
            return Err(CliError::new(
                "The vault moved. Choose the folder again.",
                "Hvelvet er flyttet. Velg mappen på nytt.",
            ));
        }
        if self.text.trim().is_empty() && self.attachment.is_none() {
            return Err(CliError::new("Nothing to capture", "Ingenting å lagre"));
        }
        let path = if let Some(note) = &self.note {
            validate_markdown_destination(note)?;
            validate_destination(&root, note, true)?;
            if !note.is_file() {
                return Err(CliError::new(
                    "Choose an existing note inside this vault.",
                    "Velg et eksisterende notat i dette hvelvet.",
                ));
            }
            note.clone()
        } else {
            let title = if self.text.trim().is_empty() {
                "Attachment"
            } else {
                &self.text
            };
            inbox_destination(&root, Some(title), now)?
        };
        Ok((root, path))
    }

    pub(super) fn write(
        &self,
        settings: &Settings,
        now: NaiveDateTime,
    ) -> Result<PathBuf, CliError> {
        let (root, note) = self.destination(now)?;
        let mut text = self.text.clone();
        let asset = self
            .attachment
            .as_deref()
            .map(|encoded| {
                let bytes = STANDARD.decode(encoded).map_err(|_| invalid_attachment())?;
                let ext = attachment_type(&bytes)?;
                let directory = attachment_directory(&root, &note, &settings.attachments_dir)?;
                let stamp = now.format("%Y%m%d-%H%M%S-%f");
                let path = directory.join(format!("capture-{stamp}.{ext}"));
                validate_destination(&root, &path, false)?;
                let relative = crate::vault::relative_link_path_for(&root, &note, &path)
                    .ok_or_else(invalid_attachment)?;
                let url = relative
                    .split('/')
                    .map(|part| {
                        url::form_urlencoded::byte_serialize(part.as_bytes())
                            .collect::<String>()
                            .replace('+', "%20")
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                if !text.is_empty() {
                    text.push_str("\n\n");
                }
                if ext != "pdf" {
                    text.push('!');
                }
                text.push_str(&format!("[{ext}]({url})"));
                Ok::<_, CliError>((path, bytes))
            })
            .transpose()?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        let content = if self.note.is_some() {
            format!("\n\n{text}")
        } else {
            crate::inbox::content(&text, now)
        };
        if content.len() > MAX_NOTE_BYTES {
            return Err(size_error());
        }
        create_parent_directories(&root, &note)?;
        if let Some((path, bytes)) = &asset {
            create_parent_directories(&root, path)?;
            create_exclusive(path, bytes)?;
        }
        let result = if self.note.is_some() {
            append_atomically(&root, &note, content.as_bytes(), true)
        } else {
            create_exclusive(&note, content.as_bytes())
        };
        if let Err(error) = result {
            if let Some((path, bytes)) = asset {
                // Only roll back the copy created by this attempt.
                if read_bounded_bytes(&path).as_ref() == Ok(&bytes) {
                    let _ = fs::remove_file(path);
                }
            }
            return Err(error);
        }
        Ok(note)
    }
}

fn attachment_directory(root: &Path, note: &Path, configured: &str) -> Result<PathBuf, CliError> {
    let (base, relative) = match configured.strip_prefix("./") {
        Some(relative) => (note.parent().ok_or_else(invalid_attachment)?, relative),
        None => (root, configured),
    };
    if matches!(relative, "" | ".") {
        return Ok(base.to_owned());
    }
    let path = base.join(relative);
    let relative = path.strip_prefix(root).ok().and_then(Path::to_str);
    relative
        .and_then(|value| {
            crate::vault_settings_import::checked_vault_path(
                root,
                &value.replace(std::path::MAIN_SEPARATOR, "/"),
            )
        })
        .ok_or_else(|| {
            CliError::new(
                "Check the attachment folder in Rísta settings.",
                "Kontroller vedleggsmappen i innstillingene for Rísta.",
            )
        })
}

fn invalid_attachment() -> CliError {
    CliError::new(
        "Choose a PNG, JPEG, GIF or PDF up to 2 MiB.",
        "Velg en PNG-, JPEG-, GIF- eller PDF-fil på opptil 2 MiB.",
    )
}

fn attachment_type(data: &[u8]) -> Result<&'static str, CliError> {
    if data.len() > MAX_NOTE_BYTES {
        return Err(invalid_attachment());
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Ok("jpg")
    } else if data.starts_with(b"GIF89a") || data.starts_with(b"GIF87a") {
        Ok("gif")
    } else if data.starts_with(b"%PDF-") {
        Ok("pdf")
    } else {
        Err(invalid_attachment())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            vault: super::super::tests::temp_dir().canonicalize().unwrap(),
            note: None,
            text: "Tromsø 🐟".into(),
            attachment: None,
        }
    }

    #[test]
    fn desktop_capture_rejects_invalid_or_oversized_transfers_before_dispatch() {
        assert!(read_request(&mut b"{}".as_slice()).is_err());
        assert!(read_request(&mut vec![b' '; MAX_FRAME_BYTES].as_slice()).is_err());
        let data = serde_json::to_vec(&draft()).unwrap();
        assert!(matches!(
            read_request(&mut data.as_slice()).unwrap(),
            Startup::Headless(CliRequest {
                command: Command::DesktopCapture(_),
                origin: RequestOrigin::Terminal,
            })
        ));
    }

    #[test]
    fn desktop_capture_preserves_an_attachment_and_never_replaces_a_collision() {
        let mut draft = draft();
        let bytes = include_bytes!("../../public/icon.png");
        draft.attachment = Some(STANDARD.encode(bytes));
        let settings = Settings {
            attachments_dir: "./My files".into(),
            ..Settings::default()
        };
        let now = chrono::Local::now().naive_local();
        let saved = draft.write(&settings, now).unwrap();
        let text = fs::read_to_string(&saved).unwrap();
        assert!(text.contains("Tromsø 🐟\n\n![png](./My%20files/capture-"));
        let inbox = draft.vault.join("Inbox");
        let asset = fs::read_dir(inbox.join("My files"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read(&asset).unwrap(), bytes);
        assert!(draft.write(&settings, now).is_err());
        assert_eq!(fs::read(&asset).unwrap(), bytes);
        assert_eq!(fs::read_dir(inbox).unwrap().count(), 2);
    }

    #[test]
    fn desktop_capture_rejects_missing_or_unsafe_destinations_then_allows_retry() {
        let mut draft = draft();
        let now = chrono::Local::now().naive_local();
        let settings = Settings::default();
        let missing = draft.vault.join("Borte");
        let err = canonical_vault(&missing).unwrap_err();
        assert_eq!(
            err.message(Language::Norwegian),
            format!("Finner ikke hvelvet «{}».", missing.display())
        );
        draft.note = Some(draft.vault.join("lost.md"));
        assert!(draft.write(&settings, now).is_err());
        draft.note = Some(draft.vault.join("../outside.md"));
        assert!(draft.write(&settings, now).is_err());
        draft.note = None;
        draft.text = "  \n".into();
        assert!(draft.write(&settings, now).is_err());
        draft.attachment = Some(STANDARD.encode(b"unknown"));
        assert!(draft.write(&settings, now).is_err());
        assert_eq!(fs::read_dir(&draft.vault).unwrap().count(), 0);
        draft.attachment = Some(STANDARD.encode(b"%PDF-1.4\n"));
        let path = draft.write(&settings, now).unwrap();
        assert!(fs::read_to_string(path)
            .unwrap()
            .contains("[pdf](../attachments/"));
    }

    #[test]
    fn desktop_capture_rolls_back_only_its_copy_if_append_fails() {
        let mut draft = draft();
        let note = draft.vault.join("full.md");
        let original = vec![b'a'; MAX_NOTE_BYTES];
        fs::write(&note, &original).unwrap();
        draft.note = Some(note.clone());
        draft.attachment = Some(STANDARD.encode(b"GIF89a"));
        let now = chrono::Local::now().naive_local();
        assert!(draft.write(&Settings::default(), now).is_err());
        assert_eq!(fs::read(note).unwrap(), original);
        assert_eq!(
            fs::read_dir(draft.vault.join("attachments"))
                .unwrap()
                .count(),
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn desktop_capture_rejects_a_redirected_vault_or_attachment_folder() {
        let mut draft = draft();
        let now = chrono::Local::now().naive_local();
        let other = super::super::tests::temp_dir().canonicalize().unwrap();
        std::os::unix::fs::symlink(&other, draft.vault.join("attachments")).unwrap();
        draft.attachment = Some(STANDARD.encode(b"GIF89a"));
        assert!(draft.write(&Settings::default(), now).is_err());
        draft.vault.push("attachments");
        draft.attachment = None;
        assert!(draft.write(&Settings::default(), now).is_err());
        assert_eq!(fs::read_dir(other).unwrap().count(), 0);
    }
}
