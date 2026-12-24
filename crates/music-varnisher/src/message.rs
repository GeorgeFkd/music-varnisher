//! Text for the user, as an id and values. The UI has the sentences, one file per language in
//! `app/src/locales`, so nothing in here is a sentence of its own.
//!
//! `msg!("backend.cover.tooBig", path = path)` needs `backend.cover.tooBig` in `en.json`, with
//! the same names in double braces. `npm run lint` checks that.

use std::{collections::BTreeMap, error::Error, fmt, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
}

/// A value inside of a sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Param {
    /// One named `count` selects the plural form
    Number(i64),
    /// Shown as it is, like names and paths
    Text(String),
    /// Translated on its own first, like the reason of an error
    Message(Message),
    /// Shown as "a, b, c"
    List(Vec<Message>),
}

/// Builds a `Message`. The id has to be written out, so that it can be found and checked.
#[macro_export]
macro_rules! msg {
    ($id:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::message::Message::new($id)$(.with(stringify!($name), $value))*
    };
}

/// Text from the operating system or a library, which can't be translated.
pub fn raw(text: impl fmt::Display) -> Param {
    Param::Text(text.to_string())
}

impl Message {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            params: BTreeMap::new(),
        }
    }

    pub fn with(mut self, name: &str, value: impl Into<Param>) -> Self {
        self.params.insert(name.to_owned(), value.into());
        self
    }

    /// The message inside of the error, or its text if it comes from somewhere else.
    pub fn from_error(error: Box<dyn Error>) -> Self {
        match error.downcast::<Message>() {
            Ok(message) => *message,
            Err(other) => msg!("backend.text", text = raw(other)),
        }
    }
}

/// Only for logs and tests, the UI shows the translation.
impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.id)?;
        let params: Vec<String> = self
            .params
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect();
        match params.is_empty() {
            true => Ok(()),
            false => write!(f, " ({})", params.join(", ")),
        }
    }
}

impl Error for Message {}

impl fmt::Display for Param {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => number.fmt(f),
            Self::Text(text) => f.write_str(text),
            Self::Message(message) => message.fmt(f),
            Self::List(messages) => {
                let parts: Vec<String> = messages.iter().map(Message::to_string).collect();
                f.write_str(&parts.join(", "))
            }
        }
    }
}

impl From<&str> for Param {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Param {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&String> for Param {
    fn from(text: &String) -> Self {
        Self::Text(text.clone())
    }
}

impl From<&Path> for Param {
    fn from(path: &Path) -> Self {
        Self::Text(path.to_string_lossy().into_owned())
    }
}

impl From<&PathBuf> for Param {
    fn from(path: &PathBuf) -> Self {
        path.as_path().into()
    }
}

impl From<Message> for Param {
    fn from(message: Message) -> Self {
        Self::Message(message)
    }
}

impl From<Vec<Message>> for Param {
    fn from(messages: Vec<Message>) -> Self {
        Self::List(messages)
    }
}

impl From<usize> for Param {
    fn from(number: usize) -> Self {
        Self::Number(i64::try_from(number).unwrap_or(i64::MAX))
    }
}

impl From<u32> for Param {
    fn from(number: u32) -> Self {
        Self::Number(number.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form that `app/src/i18n/message.ts` expects.
    #[test]
    fn is_sent_as_id_and_params() {
        let reason = msg!("reason", path = Path::new("/a"));
        let message = msg!(
            "id",
            count = 2usize,
            reason = reason.clone(),
            all = vec![reason]
        );
        let json = serde_json::to_value(&message).unwrap();
        let reason = serde_json::json!({"id": "reason", "params": {"path": "/a"}});
        assert_eq!(
            json,
            serde_json::json!({
                "id": "id",
                "params": {"count": 2, "reason": reason, "all": [reason]}
            })
        );
        assert_eq!(serde_json::from_value::<Message>(json).unwrap(), message);
    }

    #[test]
    fn messages_survive_being_boxed() {
        let message = msg!("id", name = "x");
        assert_eq!(Message::from_error(message.clone().into()), message);
        let other = Message::from_error("offline".into());
        assert_eq!(other, msg!("backend.text", text = "offline"));
    }
}
