use super::matches_prefix;

pub(super) fn rejected(
    words: &[String],
    allowed: &[Vec<String>],
    force: bool,
    git_globals: bool,
) -> Option<String> {
    let candidate = words[..2]
        .iter()
        .cloned()
        .chain(words[2..].iter().filter_map(|word| {
            if word == "-f" || word.starts_with("--force") {
                return None;
            }
            let word = word.strip_prefix('+').unwrap_or(word);
            Some(word.to_owned())
        }))
        .collect::<Vec<_>>();
    if !allowed
        .iter()
        .any(|pattern| matches_prefix(pattern, &candidate))
    {
        return None;
    }
    let reason = if force {
        "force options and force refspecs are forbidden"
    } else if git_globals {
        "global Git options are forbidden"
    } else {
        "extra words or options, including redirections, are forbidden"
    };
    Some(format!(
        "blocked proposal transfer: {reason}. Use `git push origin refs/apk2/proposals/NAME:refs/heads/apk2/NAME` as its own command without extra options. Merges are for the owner."
    ))
}
