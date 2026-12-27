//! Shared release version comparison & SHA-256 checksum parsing.

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub html_url: String,
    pub asset_url: Option<String>,
    pub asset_name: String,
    pub sums_url: Option<String>,
}

pub fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let core = v
        .trim()
        .trim_start_matches(|c: char| matches!(c, 'v' | 'V' | '.'))
        .split('-')
        .next()?;
    let mut parts = core.split('.');
    let maj = parts.next()?.parse().ok()?;
    let min = parts.next().unwrap_or("0").parse().ok()?;
    let pat = parts.next().unwrap_or("0").parse().ok()?;
    Some((maj, min, pat))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn find_expected_sha256(sums_txt: &str, asset_name: &str) -> Option<String> {
    for line in sums_txt.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_lowercase());
        }
    }
    None
}

/// Restricts update and checksum downloads to HTTPS endpoints on GitHub release hosts.
pub fn is_trusted_release_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(
        host,
        "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("v.0.5.0", "0.4.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }

    #[test]
    fn parses_sha256sums_lines() {
        let txt = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  DynamicPerch-x86_64.AppImage\n";
        assert_eq!(
            find_expected_sha256(txt, "DynamicPerch-x86_64.AppImage"),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into())
        );
        assert_eq!(find_expected_sha256(txt, "other.bin"), None);
    }
}
