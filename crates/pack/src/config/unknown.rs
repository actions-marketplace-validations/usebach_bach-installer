//! A misspelled setting. TOML's own message lists every setting a table
//! takes, which buries the one the person meant; this names it instead.

use crate::style::edit_distance;

/// The parser's error, with "did you mean" in place of the long list when a
/// known setting is close to the one written.
pub(super) fn explain(err: toml::de::Error) -> anyhow::Error {
    anyhow::anyhow!("{}", suggest(err.to_string().trim()))
}

fn suggest(message: &str) -> String {
    let Some(at) = message.find("unknown field `") else {
        return message.to_string();
    };
    let rest = &message[at + "unknown field `".len()..];
    let Some((written, list)) = rest.split_once('`') else {
        return message.to_string();
    };
    // The known names are the other quoted words: "expected one of `a`, `b`".
    let near = list
        .split('`')
        .skip(1)
        .step_by(2)
        .map(|name| (name, edit_distance(&written.to_ascii_lowercase(), name)))
        // Two edits in a short word would make anything "close".
        .filter(|(name, distance)| *distance <= 2.min(name.len().saturating_sub(1) / 2 + 1))
        .min_by_key(|(_, distance)| *distance);
    match near {
        Some((name, _)) => format!("{}unknown setting `{written}`; did you mean `{name}`?", &message[..at]),
        None => message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typo_gets_the_setting_that_was_meant() {
        let message = "at line 1\nunknown field `acent`, expected one of `output`, `accent`, `logo`";
        assert_eq!(suggest(message), "at line 1\nunknown setting `acent`; did you mean `accent`?");
        assert_eq!(suggest("unknown field `flies`, expected `app` or `files`"), "unknown setting `flies`; did you mean `files`?");
    }

    #[test]
    fn something_unlike_every_setting_keeps_the_list() {
        let message = "unknown field `zebra`, expected one of `output`, `logo`";
        assert_eq!(suggest(message), message);
        assert_eq!(suggest("key with no value"), "key with no value");
    }
}
