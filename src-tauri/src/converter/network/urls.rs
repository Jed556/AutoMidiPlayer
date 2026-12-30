//! Only approved metadata and weight GETs may follow a release redirect.
//! Audio, provider controls and status checks never use this policy.
use super::{Result, Url};
use crate::discovery::check_public_url;

pub(super) fn public(raw: &str) -> Result<Url> {
    const ERROR: &str = "Enter a public HTTPS address without credentials or a fragment.";
    if raw.len() > 2048
        || !raw.starts_with("https://")
        || raw.starts_with("https:///")
        || raw.contains('\\')
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || raw[8..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .contains('@')
    {
        return Err(ERROR.into());
    }
    let url = Url::parse(raw).map_err(|_| ERROR)?;
    check_public_url(&url).map_err(|_| ERROR)?;
    let host = url.host_str().ok_or(ERROR)?;
    if !host.contains('.')
        || host.ends_with('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.ends_with(".internal")
    {
        return Err(ERROR.into());
    }
    Ok(url)
}

pub(in crate::converter) fn manifest(input: &str) -> Result<String> {
    let mut url = public(input.trim())?;
    if url.query().is_some() {
        return Err("Use a manifest URL without query parameters.".into());
    }
    let path = url.path().trim_matches('/');
    if url.host_str() == Some("github.com") {
        let parts = path.split('/').collect::<Vec<_>>();
        if parts.len() == 2 {
            let owner = parts[0];
            let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
            if [owner, repo].iter().any(|p| {
                p.is_empty()
                    || matches!(*p, "." | "..")
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            }) {
                return Err("Enter the GitHub repository URL.".into());
            }
            url.set_path(&format!(
                "/{owner}/{repo}/releases/latest/download/manifest.json"
            ));
        } else if !path.ends_with("/manifest.json") {
            return Err("Enter the GitHub repository or a direct manifest URL.".into());
        }
    } else if url.path().ends_with('/') {
        url.set_path(&format!("{}manifest.json", url.path()));
    }
    Ok(url.to_string())
}

pub(in crate::converter) fn endpoint(raw: &str) -> Result<String> {
    let url = public(raw)?;
    let path = raw[8..].split_once('/').map_or("", |(_, p)| p);
    if url.query().is_some()
        || path.trim_end_matches('/').ends_with("manifest.json")
        || path.split('/').any(|p| {
            matches!(p, "." | "..")
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return Err("Use a public HTTPS provider base URL without a query or dot segments.".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

pub(in crate::converter) fn weight(raw: &str) -> Result<()> {
    public(raw).map(|_| ())
}

pub(super) fn release_redirect(first: &Url, next: &Url, catalog: bool) -> bool {
    if next.scheme() != "https"
        || next.port().is_some()
        || next.fragment().is_some()
        || !next.username().is_empty()
        || next.password().is_some()
        || first.port().is_some()
    {
        return false;
    }
    let host = next.host_str().unwrap_or_default();
    match first.host_str() {
        Some("github.com") => {
            let Some((repo, _)) = first.path().split_once("/releases/") else {
                return false;
            };
            if host == "github.com" {
                next.path()
                    .starts_with(&format!("{repo}/releases/download/"))
                    && first.path().rsplit('/').next() == next.path().rsplit('/').next()
            } else {
                matches!(
                    host,
                    "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                )
            }
        }
        Some("huggingface.co") if !catalog => {
            host == "huggingface.co"
                || host.ends_with(".huggingface.co")
                || host.ends_with(".hf.co")
        }
        _ => false,
    }
}

#[cfg(test)]
include!("urls_tests.rs");
