//! Turning what the user types into a URL, and URLs into what the user sees.

/// `.localhost` never leaves the machine, and requests to it are answered by us.
pub const INTERNAL: &str = "https://rustychromix.localhost/";
const DISPLAY_SCHEME: &str = "rustychromix://";
const SEARCH: &str = "https://www.google.com/search?q=";

pub fn new_tab_url() -> String {
    format!("{INTERNAL}newtab")
}

pub fn history_url() -> String {
    format!("{INTERNAL}history")
}

pub fn about_url() -> String {
    format!("{INTERNAL}about")
}

/// The page shown instead of `url` after it crashed.
pub fn crashed_url(url: &str) -> String {
    format!("{INTERNAL}crashed?{}", encode(url))
}

/// The page that crashed, if `url` is a crash page.
pub fn crashed_page(url: &str) -> Option<String> {
    let encoded = url.strip_prefix(INTERNAL)?.strip_prefix("crashed?")?;
    let mut bytes = Vec::new();
    let mut rest = encoded.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = tail.get(..2).and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match (first, hex) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes).ok().filter(|page| is_web(page))
}

pub fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && !url.starts_with(INTERNAL)
}

/// What the address bar shows for a URL.
pub fn display(url: &str) -> String {
    if let Some(page) = crashed_page(url) {
        return page;
    }
    match url.strip_prefix(INTERNAL) {
        Some("newtab") => String::new(),
        Some(page) => format!("{DISPLAY_SCHEME}{page}"),
        None if url == "about:blank" => String::new(),
        None => url.to_string(),
    }
}

/// Lower-case host without port or credentials.
pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = if host_port.starts_with('[') {
        host_port.split_inclusive(']').next()?
    } else {
        host_port.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Resolves address bar text to a URL, falling back to a web search.
pub fn resolve(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if let Some(page) = lower.strip_prefix(DISPLAY_SCHEME) {
        return Some(format!("{INTERNAL}{}", page.trim_end_matches('/')));
    }
    const SCHEMES: [&str; 6] = ["http://", "https://", "file://", "about:", "data:", "view-source:"];
    if SCHEMES.iter().any(|scheme| lower.starts_with(scheme)) {
        return Some(text.to_string());
    }
    if lower.as_bytes().get(1..3) == Some(b":\\") {
        let path = text.replace('\\', "/").replace('%', "%25").replace('#', "%23").replace(' ', "%20");
        return Some(format!("file:///{path}"));
    }
    if let Some(scheme) = address_scheme(&lower) {
        return Some(format!("{scheme}://{text}"));
    }
    Some(search(text))
}

pub fn search(text: &str) -> String {
    format!("{SEARCH}{}", encode(text).replace("%20", "+"))
}

fn encode(text: &str) -> String {
    let mut url = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => url.push(byte as char),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

/// The scheme to use when the text looks like a host, `None` when it is a search.
fn address_scheme(text: &str) -> Option<&'static str> {
    if text.contains(char::is_whitespace) {
        return None;
    }
    let authority = text.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if port.is_some_and(|port| port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Some("http");
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() == 4 && labels.iter().all(|label| label.parse::<u8>().is_ok()) {
        return Some("http");
    }
    let valid = labels
        .iter()
        .all(|label| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_'));
    let tld = labels.last()?;
    let real_tld = tld.starts_with("xn--") || (tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic));
    (labels.len() >= 2 && valid && real_tld).then_some("https")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(text: &str) -> String {
        resolve(text).unwrap()
    }

    #[test]
    fn addresses_get_a_scheme() {
        assert_eq!(resolved("example.com"), "https://example.com");
        assert_eq!(resolved(" github.com/rust-lang?tab=x "), "https://github.com/rust-lang?tab=x");
        assert_eq!(resolved("localhost:3000/a"), "http://localhost:3000/a");
        assert_eq!(resolved("192.168.1.1"), "http://192.168.1.1");
        assert_eq!(resolved("http://example.com"), "http://example.com");
        assert_eq!(resolved(r"C:\a\b.html"), "file:///C:/a/b.html");
        assert_eq!(resolved(r"C:\my files\100% #1.html"), "file:///C:/my%20files/100%25%20%231.html");
    }

    #[test]
    fn everything_else_is_a_search() {
        assert_eq!(resolved("rust browser"), "https://www.google.com/search?q=rust+browser");
        assert_eq!(resolved("3.14"), "https://www.google.com/search?q=3.14");
        assert_eq!(resolved("rust"), "https://www.google.com/search?q=rust");
        assert_eq!(resolved("me@example.com"), "https://www.google.com/search?q=me%40example.com");
        assert_eq!(resolved("javascript:alert(1)"), "https://www.google.com/search?q=javascript%3Aalert%281%29");
        assert_eq!(resolved("متصفح"), "https://www.google.com/search?q=%D9%85%D8%AA%D8%B5%D9%81%D8%AD");
        assert_eq!(resolve("   "), None);
    }

    #[test]
    fn internal_pages_round_trip() {
        assert_eq!(resolved("rustychromix://history"), history_url());
        assert_eq!(display(&history_url()), "rustychromix://history");
        assert_eq!(display(&new_tab_url()), "");
        assert!(!is_web(&new_tab_url()));
    }

    #[test]
    fn crash_pages_remember_the_address() {
        let page = "https://a.com/x?q=1&b=%20#é";
        assert_eq!(crashed_page(&crashed_url(page)).as_deref(), Some(page));
        assert_eq!(display(&crashed_url(page)), page);
        assert_eq!(crashed_page(&crashed_url("javascript:alert(1)")), None);
        assert_eq!(crashed_page(page), None);
    }

    #[test]
    fn hosts() {
        assert_eq!(host("https://user:pw@WWW.Example.com:8080/x").as_deref(), Some("www.example.com"));
        assert_eq!(host("http://[::1]:80/").as_deref(), Some("[::1]"));
        assert_eq!(host("about:blank"), None);
    }
}
