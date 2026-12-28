use globset::{Glob, GlobSetBuilder};
use pp_ir::{PathMatcher, TextMatcher};
use regex::{Regex, RegexBuilder};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MatcherError {
    #[error("invalid regex `{pattern}` (flags `{flags}`): {source}")]
    InvalidRegex {
        pattern: String,
        flags: String,
        #[source]
        source: regex::Error,
    },
    #[error("invalid glob `{pattern}`: {source}")]
    InvalidGlob {
        pattern: String,
        #[source]
        source: globset::Error,
    },
}

pub fn compile_regex(pattern: &str, flags: &str) -> Result<Regex, MatcherError> {
    let mut builder = RegexBuilder::new(pattern);
    for ch in flags.chars() {
        match ch {
            'i' => {
                builder.case_insensitive(true);
            }
            'm' => {
                builder.multi_line(true);
            }
            's' => {
                builder.dot_matches_new_line(true);
            }
            'g' | 'u' | 'y' | 'd' | 'v' => {}
            _ => {}
        }
    }
    builder.build().map_err(|source| MatcherError::InvalidRegex {
        pattern: pattern.to_string(),
        flags: flags.to_string(),
        source,
    })
}

pub fn matches_text(matcher: &TextMatcher, input: &str) -> Result<bool, MatcherError> {
    match matcher {
        TextMatcher::Literal { value } => Ok(input.contains(value)),
        TextMatcher::Regex { pattern, flags } => {
            let re = compile_regex(pattern, flags)?;
            Ok(re.is_match(input))
        }
    }
}

pub fn replace_text(
    matcher: &TextMatcher,
    input: &str,
    replacement: &str,
) -> Result<(String, bool), MatcherError> {
    match matcher {
        TextMatcher::Literal { value } => {
            if !input.contains(value) {
                return Ok((input.to_string(), false));
            }
            Ok((input.replace(value, replacement), true))
        }
        TextMatcher::Regex { pattern, flags } => {
            let re = compile_regex(pattern, flags)?;
            if !re.is_match(input) {
                return Ok((input.to_string(), false));
            }
            let replaced = if flags.contains('g') {
                re.replace_all(input, replacement).into_owned()
            } else {
                re.replace(input, replacement).into_owned()
            };
            Ok((replaced, true))
        }
    }
}

fn expand_tilde(pattern: &str) -> String {
    if let Some(rest) = pattern.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return format!("{}/{}", home.to_string_lossy().trim_end_matches('/'), rest);
        }
    } else if pattern == "~" {
        if let Some(home) = dirs::home_dir() {
            return home.to_string_lossy().to_string();
        }
    }
    pattern.to_string()
}

fn normalize_candidate_paths(raw_path: &str, cwd: &Path) -> Vec<String> {
    let expanded = expand_tilde(raw_path);
    let path = PathBuf::from(&expanded);
    let mut candidates = Vec::with_capacity(3);

    let normalized_raw = expanded.replace('\\', "/");
    candidates.push(normalized_raw.clone());

    if let Some(stripped) = normalized_raw.strip_prefix("./") {
        candidates.push(stripped.to_string());
    }

    if path.is_absolute() {
        if let Ok(rel) = path.strip_prefix(cwd) {
            candidates.push(rel.to_string_lossy().replace('\\', "/"));
        }
    } else {
        let abs = cwd.join(&path);
        candidates.push(abs.to_string_lossy().replace('\\', "/"));
    }

    candidates
}

pub fn matches_path(
    matcher: &PathMatcher,
    raw_path: &str,
    cwd: &Path,
) -> Result<bool, MatcherError> {
    let candidates = normalize_candidate_paths(raw_path, cwd);

    match matcher {
        PathMatcher::Regex { pattern, flags } => {
            let re = compile_regex(pattern, flags)?;
            Ok(candidates.iter().any(|c| re.is_match(c)))
        }
        PathMatcher::Globs { patterns } => {
            let mut builder = GlobSetBuilder::new();
            for p in patterns {
                let expanded = expand_tilde(p);
                let glob = Glob::new(&expanded).map_err(|source| MatcherError::InvalidGlob {
                    pattern: p.clone(),
                    source,
                })?;
                builder.add(glob);

                // Allow `**/.env*` to also match `.env` at repo root cleanly.
                if let Some(stripped) = expanded.strip_prefix("**/") {
                    if let Ok(root_glob) = Glob::new(stripped) {
                        builder.add(root_glob);
                    }
                }
            }
            let set = builder.build().map_err(|source| MatcherError::InvalidGlob {
                pattern: patterns.join(", "),
                source,
            })?;
            Ok(candidates.iter().any(|c| set.is_match(c)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_env_and_nested_ts() {
        let cwd = Path::new("/repo");
        let env_matcher = PathMatcher::Globs {
            patterns: vec!["**/.env*".into(), "**/*.pem".into()],
        };
        assert!(matches_path(&env_matcher, ".env", cwd).unwrap());
        assert!(matches_path(&env_matcher, "/repo/apps/web/.env.local", cwd).unwrap());
        assert!(!matches_path(&env_matcher, "src/index.ts", cwd).unwrap());

        let ts_matcher = PathMatcher::Globs {
            patterns: vec!["**/*.{ts,tsx,js,jsx,json}".into()],
        };
        assert!(matches_path(&ts_matcher, "src/app/page.tsx", cwd).unwrap());
        assert!(matches_path(&ts_matcher, "package.json", cwd).unwrap());
        assert!(!matches_path(&ts_matcher, "README.md", cwd).unwrap());
    }

    #[test]
    fn regex_replace_respects_global_flag() {
        let single = TextMatcher::Regex {
            pattern: r"^\s*(npm|yarn)\s+".into(),
            flags: "".into(),
        };
        let (out, changed) = replace_text(&single, "npm install zod", "pnpm ").unwrap();
        assert!(changed);
        assert_eq!(out, "pnpm install zod");

        let global = TextMatcher::Regex {
            pattern: r"\bfetch\(".into(),
            flags: "g".into(),
        };
        let (out, changed) = replace_text(&global, "fetch(a); fetch(b);", "apiFetch(").unwrap();
        assert!(changed);
        assert_eq!(out, "apiFetch(a); apiFetch(b);");
    }
}
