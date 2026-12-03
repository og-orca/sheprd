#![allow(clippy::unwrap_used)]
use super::*;
use crate::config::Config;
use std::fs;

const URL: &str = "http://127.0.0.1:38517/";

/// Loads `[code]` as the app does at startup, with `token` in a file the
/// config names and `extra` added to the table.
fn load(token: Option<&[u8]>, url: &str, extra: &str) -> (Config, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("serve-web-token");
    if let Some(token) = token {
        fs::write(&file, token).unwrap();
    }
    let local = format!(
        // A literal string: a Windows path's backslashes are not escapes.
        "theme = \"Nord\"\n[code]\nurl = \"{url}\"\ntoken_file = '{}'\n{extra}",
        file.display()
    );
    fs::write(dir.path().join("config-gpui.local.toml"), local).unwrap();
    let config = Config::load_startup_path(
        &dir.path().join("config-gpui.toml"),
        &dir.path().join("absent.toml"),
    )
    .unwrap();
    (config, file, dir)
}

fn address(config: &Config) -> &str {
    config.code.address().map(WebUrl::as_str).unwrap()
}

#[test]
fn the_files_token_joins_an_address_without_one() {
    let (config, _, _dir) = load(Some(b"abc-123_X\n"), URL, "");
    assert_eq!(address(&config), "http://127.0.0.1:38517/?tkn=abc-123_X");
    assert_eq!(config.code.url.as_ref().unwrap().as_str(), URL);
    assert_eq!(config.diagnostic(), None);
}

#[test]
fn an_address_carrying_the_same_token_is_used_without_a_warning() {
    let (config, _, _dir) = load(Some(b"abc"), &format!("{URL}?tkn=abc"), "");
    assert_eq!(address(&config), "http://127.0.0.1:38517/?tkn=abc");
    assert_eq!(config.diagnostic(), None);
}

#[test]
fn an_address_carrying_another_token_gets_the_files_and_a_warning() {
    let (config, _, _dir) = load(Some(b"new"), &format!("{URL}?folder=%2Ftmp&tkn=old"), "");
    assert_eq!(
        address(&config),
        "http://127.0.0.1:38517/?folder=%2Ftmp&tkn=new"
    );
    assert_eq!(
        config.diagnostic().as_deref(),
        Some("config-gpui.local.toml: [code] url carries ?tkn=, which token_file replaces")
    );
}

#[test]
fn start_mode_ignores_the_file_and_warns() {
    // The file is absent: start mode must not even read it.
    let (config, _, _dir) = load(None, &format!("{URL}?tkn=old"), "mode = \"start\"\n");
    assert_eq!(
        config.code.file_token,
        FileToken {
            problem: Some(TokenProblem::StartMode),
            ..FileToken::default()
        }
    );
    assert_eq!(address(&config), "http://127.0.0.1:38517/?tkn=old");
    assert_eq!(
        config.diagnostic().as_deref(),
        Some(
            "config-gpui.local.toml: [code] token_file is ignored with mode = \"start\", \
             where Sheprd makes its own token"
        )
    );
}

#[test]
fn a_missing_file_warns_with_its_path_and_the_rest_still_loads() {
    let (config, file, _dir) = load(None, URL, "");
    assert_eq!(config.theme, "Nord");
    assert_eq!(address(&config), URL);
    let warning = config.diagnostic().unwrap();
    assert!(warning.contains(&file.display().to_string()), "{warning}");
    assert!(warning.contains("cannot be read"), "{warning}");
}

#[test]
fn a_corrupt_file_warns_with_its_path_and_the_address_stays_as_written() {
    let oversized = vec![b'a'; MAX_TOKEN_BYTES as usize + 1];
    for corrupt in [
        &b"\xff\xfe\x00garbage"[..],
        b"",
        b" \n",
        b"two words",
        b"tkn&folder=/etc",
        &oversized,
    ] {
        let (config, file, _dir) = load(Some(corrupt), &format!("{URL}?tkn=old"), "");
        assert_eq!(config.theme, "Nord");
        assert_eq!(address(&config), "http://127.0.0.1:38517/?tkn=old");
        let warning = config.diagnostic().unwrap();
        assert!(warning.contains(&file.display().to_string()), "{warning}");
        assert!(
            warning.ends_with("holds no connection token"),
            "{corrupt:?}: {warning}"
        );
    }
}

#[test]
fn only_the_configured_server_gets_the_files_token_from_settings() {
    let (config, _, _dir) = load(Some(b"abc"), URL, "");
    let typed = |text: &str| config.code.with_file_token(WebUrl::try_from(text).unwrap());
    // The configured origin, as the field shows it, gets the token.
    assert_eq!(typed(URL).as_str(), "http://127.0.0.1:38517/?tkn=abc");
    // A token the user typed is kept.
    assert_eq!(
        typed("http://127.0.0.1:38517/?tkn=typed").as_str(),
        "http://127.0.0.1:38517/?tkn=typed"
    );
    // Another port, host, or scheme never sees the secret.
    for other in [
        "http://127.0.0.1:9000/",
        "https://their-site.example/",
        "https://127.0.0.1:38517/",
    ] {
        assert_eq!(typed(other).as_str(), other);
    }
    // The saved address, unedited, tests as pages use it, even when it
    // carries an older token.
    let (config, _, _dir) = load(Some(b"new"), &format!("{URL}?tkn=old"), "");
    let saved = config.code.url.clone().unwrap();
    assert_eq!(
        config.code.with_file_token(saved).as_str(),
        "http://127.0.0.1:38517/?tkn=new"
    );
    // Without a token file nothing changes.
    let unset = CodeConfig::default();
    let url = WebUrl::try_from(URL).unwrap();
    assert_eq!(unset.with_file_token(url.clone()), url);
}

#[test]
fn a_leading_tilde_names_the_home_directory() {
    let home = Path::new("/Users/someone");
    assert_eq!(
        expand(Path::new("~/.vscode/cli/serve-web-token"), Some(home)),
        Path::new("/Users/someone/.vscode/cli/serve-web-token")
    );
    assert_eq!(expand(Path::new("~/x"), None), Path::new("~/x"));
    assert_eq!(
        expand(Path::new("/abs/~/x"), Some(home)),
        Path::new("/abs/~/x")
    );
    assert_eq!(
        expand(Path::new("~user/x"), Some(home)),
        Path::new("~user/x")
    );
}

#[test]
fn without_a_token_file_nothing_changes() {
    let config = Config::parse("[code]\nurl = \"http://127.0.0.1:1/?tkn=a\"\n").unwrap();
    assert_eq!(address(&config), "http://127.0.0.1:1/?tkn=a");
    assert_eq!(config.code.file_token, FileToken::default());
}

#[test]
fn the_config_check_reports_the_token_file_too() {
    let (_, file, dir) = load(None, URL, "");
    let config = Config::check_files_at(
        &dir.path().join("config-gpui.toml"),
        &dir.path().join("absent.toml"),
    )
    .unwrap();
    let warning = config.diagnostic().unwrap();
    assert!(warning.contains(&file.display().to_string()), "{warning}");
}
