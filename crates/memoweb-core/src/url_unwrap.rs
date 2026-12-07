//! Recovery of real page addresses hidden behind extension wrapper URLs.
//!
//! Several common extensions replace a tab's address with one of their own and
//! keep the original as a parameter. A session captured without undoing this
//! would restore extension pages instead of the user's pages, so unwrapping is
//! part of capture, not a cosmetic step.
//!
//! Three wrapper shapes are handled:
//!
//! * Tab suspenders that use a query string, e.g.
//!   `chrome-extension://<id>/replaced/index.html?state=redirect&title=...&url=<escaped>`
//! * Suspenders that use the fragment instead, as The Great Suspender did:
//!   `chrome-extension://<id>/suspended.html#ttl=...&uri=<escaped>`
//! * Chrome's bundled PDF viewer, which appends the document address to its
//!   own path: `chrome-extension://oemmndcbldboiebfnladdacbdfmadadm/https://host/a.pdf`
//!
//! Anything we do not recognise is returned untouched: it is better to restore
//! an odd address than to silently drop a tab.

/// Extension id of the PDF viewer bundled with Chrome.
pub const PDF_VIEWER_EXTENSION_ID: &str = "oemmndcbldboiebfnladdacbdfmadadm";

/// Query or fragment keys that carry the wrapped address, in priority order.
const URL_KEYS: &[&str] = &["url", "uri", "u", "target"];

/// Keys that carry the wrapped page title.
const TITLE_KEYS: &[&str] = &["title", "t"];

/// Result of inspecting a tab address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwrapped {
    /// The address to reopen.
    pub url: String,
    /// Title found in the wrapper, when it carried one.
    pub title: Option<String>,
    /// The original wrapper address, kept for the record when unwrapping
    /// changed something. `None` means the input was already a real address.
    pub wrapped: Option<String>,
}

impl Unwrapped {
    /// Build a result for an address that needed no change.
    fn untouched(url: &str) -> Self {
        return Self {
            url: url.to_string(),
            title: None,
            wrapped: None,
        };
    }
}

/// Recover the real address behind a possible extension wrapper.
///
/// ```
/// # use memoweb_core::url_unwrap::unwrap_url;
/// let got = unwrap_url(
///     "chrome-extension://abc/replaced/index.html?state=redirect&url=https%3A%2F%2Fexample.org%2Fa",
/// );
/// assert_eq!(got.url, "https://example.org/a");
/// ```
pub fn unwrap_url(url: &str) -> Unwrapped {
    if !is_extension_url(url) {
        return Unwrapped::untouched(url);
    }

    // Viewer extensions keep the document address verbatim in their path.
    if let Some(inner) = path_target(url) {
        return Unwrapped {
            url: inner,
            title: None,
            wrapped: Some(url.to_string()),
        };
    }

    // Suspenders put the original address in the query string or the fragment.
    for params in [query_of(url), fragment_of(url)] {
        let Some(params) = params else { continue };
        let decoded = parse_params(params);
        if let Some(inner) = pick(&decoded, URL_KEYS) {
            if looks_like_page_url(&inner) {
                return Unwrapped {
                    url: inner,
                    title: pick(&decoded, TITLE_KEYS).filter(|t| return !t.is_empty()),
                    wrapped: Some(url.to_string()),
                };
            }
        }
    }

    return Unwrapped::untouched(url);
}

/// True for `chrome-extension://` and the Firefox equivalent.
fn is_extension_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    return lower.starts_with("chrome-extension://") || lower.starts_with("moz-extension://");
}

/// The address a viewer extension appended to its own path, if there is one.
///
/// Chrome's bundled PDF viewer ([`PDF_VIEWER_EXTENSION_ID`]) does this, and so
/// do several third-party viewers, so the extension id is not checked: what
/// matters is that the path itself is a page address. Both the plain and the
/// percent-encoded spelling are accepted.
fn path_target(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("chrome-extension://")
        .or_else(|| return url.strip_prefix("moz-extension://"))?;
    let (_id, path) = rest.split_once('/')?;
    if looks_like_page_url(path) {
        return Some(path.to_string());
    }
    // Some viewers escape the address they embed.
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?
        .into_owned();
    return looks_like_page_url(&decoded).then_some(decoded);
}

/// The query string of a URL, without the leading `?`.
fn query_of(url: &str) -> Option<&str> {
    let after = url.split_once('?')?.1;
    // A fragment ends the query string.
    return Some(after.split('#').next().unwrap_or(after));
}

/// The fragment of a URL, without the leading `#`.
fn fragment_of(url: &str) -> Option<&str> {
    return url.split_once('#').map(|(_, f)| return f);
}

/// Decode `a=1&b=2` into pairs, undoing percent-encoding and `+`.
fn parse_params(raw: &str) -> Vec<(String, String)> {
    return form_urlencoded::parse(raw.as_bytes())
        .map(|(k, v)| return (k.into_owned(), v.into_owned()))
        .collect();
}

/// First value among `keys` present in the decoded parameters.
fn pick(params: &[(String, String)], keys: &[&str]) -> Option<String> {
    return keys.iter().find_map(|key| {
        return params
            .iter()
            .find(|(k, _)| return k.eq_ignore_ascii_case(key))
            .map(|(_, v)| return v.clone());
    });
}

/// Whether a recovered string is plausibly a page we can reopen.
///
/// Restricted to the schemes a browser will accept on its command line, which
/// also stops us from treating a stray parameter as an address.
fn looks_like_page_url(candidate: &str) -> bool {
    let lower = candidate.to_ascii_lowercase();
    return ["http://", "https://", "file://", "ftp://"]
        .iter()
        .any(|scheme| return lower.starts_with(scheme));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_url_is_untouched() {
        let got = unwrap_url("https://example.org/page?url=https://decoy.test/");
        assert_eq!(got.url, "https://example.org/page?url=https://decoy.test/");
        assert_eq!(got.wrapped, None);
        assert_eq!(got.title, None);
    }

    #[test]
    fn query_style_suspender_is_unwrapped_with_title() {
        // Shape produced by Tab Suspender 7.x, as observed in a real session.
        let url = "chrome-extension://iaiomicjabeggjcfkbimgmglanimpnae/replaced/index.html\
                   ?state=redirect&title=Terminator%C2%A0II%20%7C%20CNRS\
                   &url=https%3A%2F%2Flejournal.cnrs.fr%2Fbillets%2Fterminator\
                   &favIconUrl=https%3A%2F%2Flejournal.cnrs.fr%2Ffavicon.ico&theme=light";
        let got = unwrap_url(url);
        assert_eq!(got.url, "https://lejournal.cnrs.fr/billets/terminator");
        assert_eq!(got.title.as_deref(), Some("Terminator\u{a0}II | CNRS"));
        assert_eq!(got.wrapped.as_deref(), Some(url));
    }

    #[test]
    fn fragment_style_suspender_is_unwrapped() {
        let got = unwrap_url(
            "chrome-extension://klbibkeccnjlkjkiokjodocebajanakg/suspended.html\
             #ttl=Hello&pos=0&uri=https%3A%2F%2Frust-lang.org%2F",
        );
        assert_eq!(got.url, "https://rust-lang.org/");
        assert!(got.wrapped.is_some());
    }

    #[test]
    fn pdf_viewer_path_is_unwrapped() {
        let got = unwrap_url(
            "chrome-extension://oemmndcbldboiebfnladdacbdfmadadm/https://arxiv.org/pdf/2611.15135",
        );
        assert_eq!(got.url, "https://arxiv.org/pdf/2611.15135");
        assert!(got.wrapped.is_some());
    }

    #[test]
    fn unknown_extension_page_is_kept_as_is() {
        // No recoverable address: keep it rather than lose the tab.
        let url = "chrome-extension://abcdef/options.html?theme=dark";
        let got = unwrap_url(url);
        assert_eq!(got.url, url);
        assert_eq!(got.wrapped, None);
    }

    #[test]
    fn non_http_parameter_is_not_mistaken_for_a_page() {
        let got = unwrap_url("chrome-extension://abcdef/x.html?url=javascript%3Aalert(1)");
        assert_eq!(
            got.url,
            "chrome-extension://abcdef/x.html?url=javascript%3Aalert(1)"
        );
        assert_eq!(got.wrapped, None);
    }

    #[test]
    fn any_viewer_extension_path_is_recovered() {
        // Same shape as the bundled PDF viewer, but a third-party extension id.
        let got = unwrap_url("chrome-extension://someotherid/https://example.org/a.pdf");
        assert_eq!(got.url, "https://example.org/a.pdf");
        assert!(
            got.wrapped.is_some(),
            "a path that is itself a URL is recovered"
        );
    }

    #[test]
    fn percent_encoded_viewer_path_is_recovered() {
        let got = unwrap_url(
            "chrome-extension://oemmndcbldboiebfnladdacbdfmadadm/https%3A%2F%2Fex.org%2Fa.pdf",
        );
        assert_eq!(got.url, "https://ex.org/a.pdf");
    }

    #[test]
    fn firefox_extension_wrapper_is_handled() {
        let got = unwrap_url(
            "moz-extension://1234-5678/suspended.html#uri=https%3A%2F%2Fexample.org%2Fb",
        );
        assert_eq!(got.url, "https://example.org/b");
    }
}
