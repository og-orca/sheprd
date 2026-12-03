//! `[code] token_file`: the connection token of the VS Code server at
//! `[code] url`, read from a file such as the one `code serve-web` keeps, so
//! the token stays out of a config file kept in version control.
use super::{CodeConfig, CodeMode};
use crate::{browser::WebUrl, i18n::fl};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

/// The query parameter that carries `code serve-web`'s connection token.
const TOKEN: &str = "tkn";

/// A token file is a few dozen bytes; anything past this is not one.
const MAX_TOKEN_BYTES: u64 = 4096;

/// What `token_file` gave, set at load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FileToken {
    /// The token the file holds.
    token: Option<String>,
    /// `url` carrying that token.
    url: Option<WebUrl>,
    /// Why the file went unused, or what it replaced, for the load's warning.
    problem: Option<TokenProblem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TokenProblem {
    /// `mode = "start"`: the app makes the token of the server it starts.
    StartMode,
    /// `url` carried a different `?tkn=`, which the file's token replaced.
    Replaced,
    /// The file could not be read.
    Unreadable { path: PathBuf, kind: io::ErrorKind },
    /// The file holds no token `code serve-web` accepts.
    Invalid { path: PathBuf },
}

impl CodeConfig {
    /// The address VS Code pages use in `address` mode: `url`, carrying the
    /// token from `token_file` when that gave one.
    pub(crate) fn address(&self) -> Option<&WebUrl> {
        self.file_token.url.as_ref().or(self.url.as_ref())
    }

    /// An address typed in Settings, carrying the token from `token_file`
    /// only when it names the configured `url`'s origin and carries no
    /// token of its own: the secret must reach no other server, and a token
    /// the user typed is theirs to test. The saved `url` itself, unedited,
    /// is the address pages use, whatever `?tkn=` it carries.
    pub(crate) fn with_file_token(&self, url: WebUrl) -> WebUrl {
        let (Some(token), Some(configured)) = (&self.file_token.token, &self.url) else {
            return url;
        };
        if &url == configured {
            return self.address().cloned().unwrap_or(url);
        }
        if url.origin() != configured.origin() || token_of(&url).is_some() {
            return url;
        }
        with_token(&url, token).unwrap_or(url)
    }

    /// Reads `token_file`, a leading `~` naming `home`. Off the UI thread,
    /// as part of a load.
    pub(super) fn read_token_file(&mut self, home: Option<&Path>) {
        let Some(path) = &self.token_file else {
            return;
        };
        if self.mode == Some(CodeMode::Start) {
            self.file_token = FileToken {
                problem: Some(TokenProblem::StartMode),
                ..FileToken::default()
            };
            return;
        }
        let path = expand(path, home);
        self.file_token = resolve(self.url.as_ref(), &path, read_bounded(&path));
    }

    /// The warning line for what `token_file` did, if it needs one.
    pub(super) fn token_diagnostic(&self, max_chars: usize) -> Option<String> {
        let shown =
            |path: &Path| sheprd_client::text::safe_text(&path.to_string_lossy(), max_chars);
        Some(match self.file_token.problem.as_ref()? {
            TokenProblem::StartMode => fl!("config-diagnostic-code-token-start"),
            TokenProblem::Replaced => fl!("config-diagnostic-code-token-replaced"),
            TokenProblem::Unreadable { path, kind } => fl!(
                "config-diagnostic-code-token-unreadable",
                path = shown(path),
                reason = kind.to_string()
            ),
            TokenProblem::Invalid { path } => {
                fl!("config-diagnostic-code-token-invalid", path = shown(path))
            }
        })
    }
}

/// What reading `path` gave, with `url` the configured address.
fn resolve(url: Option<&WebUrl>, path: &Path, read: io::Result<String>) -> FileToken {
    let problem = |problem| FileToken {
        problem: Some(problem),
        ..FileToken::default()
    };
    let text = match read {
        Ok(text) => text,
        // Not UTF-8, so not a token.
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            return problem(TokenProblem::Invalid { path: path.into() });
        }
        Err(error) => {
            return problem(TokenProblem::Unreadable {
                path: path.into(),
                kind: error.kind(),
            });
        }
    };
    let token = text.trim();
    if !valid_token(token) {
        return problem(TokenProblem::Invalid { path: path.into() });
    }
    let replaced = url
        .and_then(token_of)
        .is_some_and(|carried| carried != token);
    FileToken {
        token: Some(token.to_owned()),
        url: url.and_then(|url| with_token(url, token)),
        problem: replaced.then_some(TokenProblem::Replaced),
    }
}

/// The characters `code serve-web` allows in a connection token.
fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// `path` with a leading `~` component replaced by `home`.
fn expand(path: &Path, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}

/// The file's text, failing as `InvalidData` past [`MAX_TOKEN_BYTES`].
fn read_bounded(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(MAX_TOKEN_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_TOKEN_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

/// The `?tkn=` `url` carries.
fn token_of(url: &WebUrl) -> Option<String> {
    url::Url::parse(url.as_str())
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == TOKEN)
        .map(|(_, value)| value.into_owned())
}

/// `url` with its `?tkn=` set to `token`, replacing any it carried.
fn with_token(url: &WebUrl, token: &str) -> Option<WebUrl> {
    let mut parsed = url::Url::parse(url.as_str()).ok()?;
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(key, _)| key != TOKEN)
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    parsed
        .query_pairs_mut()
        .clear()
        .extend_pairs(kept)
        .append_pair(TOKEN, token);
    WebUrl::try_from(String::from(parsed)).ok()
}

#[cfg(test)]
mod tests;
