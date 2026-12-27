//! Routes as paths: the trait an application implements, and the percent-encoding.

use std::fmt::Write as _;

/// A route that can be written as a path and read back, for the browser's address,
/// links that open the application and the command line.
///
/// ```
/// use sagui_widgets::{PathParts, RoutePath};
///
/// enum Route {
///     Overview,
///     Server(String),
/// }
///
/// impl RoutePath for Route {
///     fn to_path(&self) -> String {
///         match self {
///             Route::Overview => "/".into(),
///             Route::Server(name) => PathParts::new(["servers", name]).to_string(),
///         }
///     }
///
///     fn from_path(path: &str) -> Option<Self> {
///         match PathParts::parse(path).segments()[..] {
///             [] => Some(Route::Overview),
///             ["servers", name] => Some(Route::Server(name.to_owned())),
///             _ => None,
///         }
///     }
/// }
///
/// assert_eq!(Route::Server("a/b".into()).to_path(), "/servers/a%2Fb");
/// ```
pub trait RoutePath: Sized {
    /// The path of the route, which starts with `/` and may have a query.
    fn to_path(&self) -> String;
    /// The route of `path`, or `None` if no route has that path.
    fn from_path(path: &str) -> Option<Self>;
}

/// The segments and query of a path, percent-encoded when written and decoded
/// when read. Write it with `to_string`.
///
/// Segments that are `.` or `..` do not survive a browser's address.
///
/// ```
/// use sagui_widgets::PathParts;
/// let path = PathParts::new(["connections"]).with("server", "nats 01").to_string();
/// assert_eq!(path, "/connections?server=nats%2001");
/// assert_eq!(PathParts::parse(&path).get("server"), Some("nats 01"));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PathParts {
    segments: Vec<String>,
    query: Vec<(String, String)>,
}

impl PathParts {
    /// A path of these segments, `/` with none.
    pub fn new<S: Into<String>>(segments: impl IntoIterator<Item = S>) -> Self {
        Self {
            segments: segments.into_iter().map(Into::into).collect(),
            query: Vec::new(),
        }
    }

    /// Reads a path such as `/servers/nats-01?tab=2`. A `/` at the end and a
    /// fragment after `#` are left out.
    pub fn parse(path: &str) -> Self {
        let path = path.split('#').next().unwrap_or_default();
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let path = path.strip_prefix('/').unwrap_or(path);
        let path = path.strip_suffix('/').unwrap_or(path);
        let segments = match path {
            "" => Vec::new(),
            path => path.split('/').map(decode).collect(),
        };
        let query = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                // Forms write a space as `+`.
                let decode = |part: &str| decode(&part.replace('+', " "));
                (decode(name), decode(value))
            })
            .collect();
        Self { segments, query }
    }

    /// Adds a query parameter.
    #[inline(never)]
    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((name.into(), value.into()));
        self
    }

    /// The segments, to match against.
    pub fn segments(&self) -> Vec<&str> {
        self.segments.iter().map(String::as_str).collect()
    }

    /// The first query parameter called `name`.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }
}

impl std::fmt::Display for PathParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.segments.is_empty() {
            f.write_char('/')?;
        }
        for segment in &self.segments {
            f.write_char('/')?;
            encode(f, segment)?;
        }
        for (index, (name, value)) in self.query.iter().enumerate() {
            f.write_char(if index == 0 { '?' } else { '&' })?;
            encode(f, name)?;
            f.write_char('=')?;
            encode(f, value)?;
        }
        Ok(())
    }
}

fn encode(f: &mut std::fmt::Formatter<'_>, text: &str) -> std::fmt::Result {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            f.write_char(char::from(byte))?;
        } else {
            write!(f, "%{byte:02X}")?;
        }
    }
    Ok(())
}

/// A `%` that is not followed by two hex digits stays as it is.
fn decode(text: &str) -> String {
    let digit = |byte: Option<&u8>| char::from(*byte?).to_digit(16);
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = (digit(bytes.get(at + 1)), digit(bytes.get(at + 2)));
        if bytes[at] == b'%'
            && let (Some(high), Some(low)) = pair
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        for segments in [
            &["servers", "a/b?c#d%e+f g"][..],
            &["é", "日本"],
            &["", "x"],
        ] {
            let parts = PathParts::new(segments.iter().copied()).with("q&=", "a b+c&d=e");
            assert_eq!(PathParts::parse(&parts.to_string()), parts);
        }
        assert_eq!(PathParts::default().to_string(), "/");
        assert!(PathParts::parse("/").segments().is_empty());
        assert!(PathParts::parse("").segments().is_empty());
        assert_eq!(PathParts::parse("/a/#top").segments(), ["a"]);
    }

    #[test]
    fn what_is_not_encoded_well_is_kept() {
        assert_eq!(
            PathParts::parse("/100%/%zz/%4").segments(),
            ["100%", "%zz", "%4"]
        );
        assert_eq!(PathParts::parse("/a?x=1+2&y").get("x"), Some("1 2"));
        assert_eq!(PathParts::parse("/a?y").get("y"), Some(""));
    }
}
