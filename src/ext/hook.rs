mod push_diagnostic;

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use serde::Deserialize;

use crate::core::policy;
use crate::core::repository::{github_identity, is_git_push, Git};

#[derive(Deserialize)]
struct Event {
    tool_name: String,
    cwd: Option<PathBuf>,
    tool_input: Option<serde_json::Value>,
}

pub fn claude() -> ExitCode {
    match evaluate() {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("apk2: {reason}");
            ExitCode::from(2)
        }
    }
}

fn evaluate() -> Result<(), String> {
    let event: Event =
        serde_json::from_reader(io::stdin().lock()).map_err(|error| error.to_string())?;
    if event.tool_name != "Bash" {
        return Ok(());
    }
    let cwd = match event.cwd {
        Some(path) => path,
        None => std::env::current_dir().map_err(|error| error.to_string())?,
    };
    let command = event
        .tool_input
        .as_ref()
        .and_then(|input| input["command"].as_str())
        .ok_or("missing Bash command in PreToolUse input")?;
    let root = Git::new(&cwd).root().map_err(|error| error.to_string())?;
    let git = Git::new(&root);
    let identity = github_identity(&git.origin().map_err(|error| error.to_string())?)
        .ok_or("unsupported origin or GitHub repository identity mismatch")?;
    let loaded = policy::head(&git, &identity)
        .and_then(policy::required)
        .map_err(|error| error.message)?;
    for mut words in shell_words(command)? {
        let basename = words[0].rsplit('/').next().unwrap_or(&words[0]);
        if matches!(basename, "git" | "gh") {
            words[0] = basename.to_owned();
        }
        if matches!(words.as_slice(), [gh, api, args @ ..] if gh == "gh" && api == "api" && args.iter().any(|arg| {
            ["-X", "--method", "-f", "-F", "--field", "--raw-field", "--input"]
                .iter().any(|option| arg.starts_with(option))
        })) {
            return Err("blocked gh api write options. Merges are for the owner.".into());
        }
        let mut git_globals = false;
        if words[0] == "git" {
            while matches!(words.get(1).map(String::as_str), Some("-C" | "-c")) {
                if words.len() < 3 {
                    return Err("incomplete Git global option".to_owned());
                }
                words.drain(1..3);
                git_globals = true;
            }
        }
        let pushing = is_git_push(&words);
        let force = pushing
            && words[2..]
                .iter()
                .any(|word| word == "-f" || word.starts_with("--force") || word.starts_with('+'));
        if !force
            && loaded.policy.hook.allow.iter().any(|pattern| {
                (!pushing || (!git_globals && pattern.len() == words.len()))
                    && matches_prefix(pattern, &words)
            })
        {
            continue;
        }
        if let Some(pattern) = loaded
            .policy
            .hook
            .deny
            .iter()
            .find(|pattern| matches_prefix(pattern, &words))
        {
            if pushing {
                if let Some(reason) =
                    push_diagnostic::rejected(&words, &loaded.policy.hook.allow, force, git_globals)
                {
                    return Err(reason);
                }
            }
            return Err(format!("blocked by hook pattern `{}`. Use `apk2 propose` and the approved proposal transfer. Merges are for the owner.", pattern.join(" ")));
        }
    }
    Ok(())
}

fn matches_prefix(pattern: &[String], words: &[String]) -> bool {
    pattern.len() <= words.len()
        && pattern
            .iter()
            .zip(words)
            .all(|(pattern, word)| wildcard(pattern, word))
}

fn wildcard(pattern: &str, word: &str) -> bool {
    let Some((prefix, remaining)) = pattern.split_once('*') else {
        return pattern == word;
    };
    let Some(word) = word.strip_prefix(prefix) else {
        return false;
    };
    let (middle, suffix) = remaining.rsplit_once('*').unwrap_or(("", remaining));
    let Some(mut word) = word.strip_suffix(suffix) else {
        return false;
    };
    for part in middle.split('*') {
        let Some((_, rest)) = word.split_once(part) else {
            return false;
        };
        word = rest;
    }
    true
}

fn shell_words(command: &str) -> Result<Vec<Vec<String>>, &'static str> {
    let mut commands = Vec::new();
    let mut words = Vec::new();
    let mut word = None::<String>;
    let mut quote = None;
    let mut chars = command.chars().peekable();
    while let Some(character) = chars.next() {
        match (quote, character) {
            (Some(current), end) if current == end => quote = None,
            (None | Some('"'), '\\') => {
                let c = chars.next().ok_or("unterminated Bash escape")?;
                if c != '\n' {
                    let word = word.get_or_insert_with(String::new);
                    if quote == Some('"') && !matches!(c, '$' | '`' | '"' | '\\') {
                        word.push('\\');
                    }
                    word.push(c);
                }
            }
            (None, '\'' | '"') => {
                word.get_or_insert_with(String::new);
                quote = Some(character);
            }
            (None, '#') if word.is_none() => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            (None, c) if c.is_whitespace() || matches!(c, '&' | ';' | '|') => {
                if let Some(word) = word.take() {
                    words.push(word);
                }
                if matches!(c, '&' | ';' | '|' | '\n') && !words.is_empty() {
                    commands.push(std::mem::take(&mut words));
                }
            }
            _ => word.get_or_insert_with(String::new).push(character),
        }
    }
    if quote.is_some() {
        return Err("unterminated Bash quote");
    }
    if let Some(word) = word {
        words.push(word);
    }
    if !words.is_empty() {
        commands.push(words);
    }
    Ok(commands)
}
