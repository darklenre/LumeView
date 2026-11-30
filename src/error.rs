//! The error type of the core modules and the text the error dialog shows for each error.

use crate::i18n::t;

/// The result of a fallible operation of the core modules.
pub type Result<T> = std::result::Result<T, Error>;

/// Why an operation failed.
#[derive(Debug)]
pub enum Error {
    /// A file system or other input/output operation failed.
    Io(std::io::Error),
    /// The `image` crate could not decode or encode an image.
    Image(image::ImageError),
    /// A ZIP (CBZ) archive could not be read.
    Archive(zip::result::ZipError),
    /// An external program could not be started. `tool` is the program as it was run.
    ToolMissing { tool: String, source: std::io::Error },
    /// An external program ran and failed. `stderr` is the part of its error output to show.
    ToolFailed {
        /// The program as it was run, shown only in `Debug` output: the dialog shows `stderr`.
        #[allow(dead_code)]
        tool: String,
        stderr: String,
    },
    /// A desktop or system service (the XDG portals, the Windows Shell) failed with this text.
    Portal(String),
    /// A fixed text, written in English and translated by [`t`].
    Message(&'static str),
    /// A fixed text, translated by [`t`], followed by the details of the failure behind it.
    Detailed { message: &'static str, detail: String },
    /// A failure without a more specific kind, shown as is.
    Other(String),
}

impl Error {
    /// The text the error dialog shows, translated into the language of the calling thread (the
    /// interface language on the UI thread, English on other threads).
    ///
    /// A `Detailed` message ending in a period is followed by a space and the detail, any other
    /// message by a colon and the detail.
    pub fn user_message(&self) -> String {
        match self {
            Self::Io(error) => error.to_string(),
            Self::Image(error) => error.to_string(),
            Self::Archive(error) => error.to_string(),
            Self::ToolMissing { tool, source } => format!(
                "{} {tool:?}: {source}. {}",
                t("Could not run"),
                t("See Help → About → Dependencies.")
            ),
            Self::ToolFailed { stderr, .. } => stderr.clone(),
            Self::Portal(text) | Self::Other(text) => text.clone(),
            Self::Message(text) => t(text),
            Self::Detailed { message, detail } if message.ends_with('.') => {
                format!("{} {detail}", t(message))
            }
            Self::Detailed { message, detail } => format!("{}: {detail}", t(message)),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) | Self::ToolMissing { source: error, .. } => Some(error),
            Self::Image(error) => Some(error),
            Self::Archive(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<image::ImageError> for Error {
    fn from(error: image::ImageError) -> Self {
        Self::Image(error)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Archive(error)
    }
}

/// Keeps tempfile's text, "failed to persist temporary file: …".
impl From<tempfile::PersistError> for Error {
    fn from(error: tempfile::PersistError) -> Self {
        Self::Io(std::io::Error::new(error.error.kind(), error.to_string()))
    }
}

/// Keeps tempfile's text, "failed to persist temporary file path: …".
impl From<tempfile::PathPersistError> for Error {
    fn from(error: tempfile::PathPersistError) -> Self {
        Self::Io(std::io::Error::new(error.error.kind(), error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_language, Language};

    #[test]
    fn message_is_translated() {
        set_language(Language::English);
        assert_eq!(Error::Message("Empty image.").user_message(), "Empty image.");
        set_language(Language::Portuguese);
        assert_eq!(Error::Message("Empty image.").user_message(), "Imagem vazia.");
    }

    #[test]
    fn tool_missing_names_the_tool() {
        set_language(Language::Portuguese);
        let source = std::io::Error::from(std::io::ErrorKind::NotFound);
        let error = Error::ToolMissing { tool: "magick".into(), source };
        assert_eq!(
            error.user_message(),
            format!(
                "Não foi possível executar \"magick\": {}. Consulte Ajuda → Sobre → Dependências.",
                std::io::Error::from(std::io::ErrorKind::NotFound)
            )
        );
    }

    #[test]
    fn tool_missing_is_translated() {
        let source = || std::io::Error::from(std::io::ErrorKind::NotFound);
        let error = Error::ToolMissing { tool: "magick".into(), source: source() };
        for (language, expected) in [
            (Language::English, "Could not run \"magick\": {}. See Help → About → Dependencies."),
            (
                Language::Spanish,
                "No se pudo ejecutar \"magick\": {}. Consulta Ayuda → Acerca de → Dependencias.",
            ),
            (
                Language::French,
                "Impossible d’exécuter \"magick\": {}. Consultez Aide → À propos → Dépendances.",
            ),
            (
                Language::Italian,
                "Impossibile eseguire \"magick\": {}. Consulta Aiuto → Informazioni → Dipendenze.",
            ),
        ] {
            set_language(language);
            assert_eq!(error.user_message(), expected.replace("{}", &source().to_string()));
        }
        set_language(Language::Portuguese);
    }

    #[test]
    fn detailed_joins_message_and_detail() {
        set_language(Language::Portuguese);
        let error = Error::Detailed { message: "Save destination", detail: "x".into() };
        assert_eq!(error.user_message(), "Salvar destino: x");
        let rotation =
            "Could not rotate this JPEG losslessly without trimming its edges. The original was preserved.";
        let error = Error::Detailed { message: rotation, detail: "x".into() };
        set_language(Language::English);
        assert_eq!(error.user_message(), format!("{rotation} x"));
        set_language(Language::Italian);
        assert_eq!(error.user_message(), format!("{} x", t(rotation)));
        assert_ne!(t(rotation), rotation);
        set_language(Language::Portuguese);
    }

    #[test]
    fn tool_failed_portal_and_other_keep_their_text() {
        set_language(Language::English);
        let failed = Error::ToolFailed { tool: "magick".into(), stderr: "Empty image.".into() };
        assert_eq!(failed.user_message(), "Empty image.");
        assert_eq!(Error::Portal("Empty image.".into()).user_message(), "Empty image.");
        assert_eq!(Error::Other("Empty image.".into()).user_message(), "Empty image.");
        assert_eq!(Error::Other("Empty image.".into()).to_string(), "Empty image.");
        set_language(Language::Portuguese);
    }

    #[test]
    fn io_error_keeps_detail() {
        let error = Error::from(std::io::Error::other("disco cheio"));
        assert_eq!(error.user_message(), "disco cheio");
        assert_eq!(error.to_string(), "disco cheio");
    }
}
