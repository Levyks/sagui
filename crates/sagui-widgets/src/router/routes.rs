//! What a host needs of a router: paths in and out. Only `App::routes` refers to
//! this, so an application without it carries none of it.

use super::{Change, Entry, History, KEY, Paths, RoutePath, Router};
use sagui_core::host::{RouteService, RouteStep};
use std::ffi::OsString;
use std::rc::Rc;

/// What `App::routes` does: `unknown` gives the route of a path that no route has.
#[doc(hidden)]
pub fn link_routes<R: RoutePath + Clone + PartialEq + 'static>(
    router: Router<R>,
    unknown: impl Fn(&str) -> R + 'static,
) {
    *router.side().paths.borrow_mut() = Some(Rc::new(Paths {
        write: R::to_path,
        read: R::from_path,
        unknown: Box::new(unknown),
    }));
    sagui_core::host::install_routes(Rc::new(Service(router)));
}

struct Service<R: 'static>(Router<R>);

impl<R: Clone + PartialEq + 'static> Service<R> {
    fn paths(&self) -> Option<Rc<Paths<R>>> {
        self.0
            .state
            .is_alive()
            .then(|| self.0.side().paths.borrow().clone())
            .flatten()
    }

    /// The route of `path`. `None` for `/` in an application that has no route
    /// for it, which then stays on its first page.
    fn route(&self, path: &str) -> Option<R> {
        let paths = self.paths()?;
        (paths.read)(path).or_else(|| (!matches!(path, "" | "/")).then(|| (paths.unknown)(path)))
    }

    /// The pages of a host's history: those the router has, the others read
    /// from their paths.
    fn entries(&self, trail: &[(u64, String)]) -> Option<Vec<Rc<Entry<R>>>> {
        let paths = self.paths()?;
        let history = self.0.history();
        let entries = trail.iter().map(|(key, path)| {
            KEY.set(KEY.get().max(*key));
            let known = history
                .entries
                .iter()
                .find(|entry| entry.key == *key && (paths.write)(&entry.route) == *path);
            if let Some(entry) = known {
                return entry.clone();
            }
            let route = (paths.read)(path)
                .or_else(|| {
                    matches!(path.as_str(), "" | "/").then(|| history.entries[0].route.clone())
                })
                .unwrap_or_else(|| (paths.unknown)(path));
            Rc::new(Entry { key: *key, route })
        });
        Some(entries.collect())
    }

    fn go(&self, path: &str) {
        if let Some(route) = self.route(path) {
            self.0.go(route);
        }
    }
}

impl<R: Clone + PartialEq + 'static> RouteService for Service<R> {
    fn start(&self, path: &str) {
        let router = self.0;
        match self.route(path) {
            Some(route) if route != router.history().current().route => {
                router.apply(Change::Replace(route));
            }
            // The host still hears where the application is.
            _ => router.tell_trail(RouteStep::Replace),
        }
    }

    fn arguments(&self, args: &[OsString], first: bool) {
        let Some(paths) = self.paths() else {
            return;
        };
        let path = args
            .iter()
            .filter_map(|arg| arg.to_str())
            .find(|arg| arg.starts_with('/') && !arg.starts_with("//"));
        // A file of this system is not a page.
        let path = path
            .filter(|path| (paths.read)(path).is_some() || !std::path::Path::new(path).exists());
        match path {
            Some(path) if first => self.start(path),
            Some(path) => self.go(path),
            None => {}
        }
    }

    fn open_url(&self, url: &str) {
        self.go(&path_of(url));
    }

    fn restore(&self, trail: Vec<(u64, String)>) {
        if let Some(entries) = self.entries(&trail).filter(|entries| !entries.is_empty()) {
            let index = entries.len() - 1;
            self.0.state.set(History { entries, index });
        }
    }

    fn moved(&self, trail: Vec<(u64, String)>) {
        let (Some(_), Some(last)) = (self.paths(), trail.last()) else {
            return;
        };
        let (router, position) = (self.0, trail.len() - 1);
        let history = router.history();
        let known = history
            .entries
            .get(position)
            .is_some_and(|entry| entry.key == last.0);
        let entries = if known {
            Some(history.entries.clone())
        } else {
            // After a jump past what the router knows.
            self.entries(&trail)
        };
        let Some(entries) = entries else {
            return;
        };
        let to = History {
            entries,
            index: position,
        };
        if to.current().key == history.current().key && to.index == history.index {
            return;
        }
        router.request(Change::Jump { to, here: true }, 0);
    }

    fn can_move(&self, forward: bool) -> bool {
        self.0.state.is_alive() && self.0.reaches(forward)
    }

    fn listen(&self, told: Box<dyn Fn(RouteStep)>) {
        if self.0.state.is_alive() {
            *self.0.side().host.borrow_mut() = Some(told.into());
        }
    }
}

/// The path of a link: after the host of a web address, and all that follows
/// `scheme://` of an address of the application's own.
fn path_of(url: &str) -> String {
    let url = url.split('#').next().unwrap_or_default();
    let (scheme, rest) = url.split_once(':').unwrap_or(("", url));
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let rest = match rest.strip_prefix("//") {
        Some(rest) if web => rest.find(['/', '?']).map_or("", |at| &rest[at..]),
        Some(rest) => rest,
        None => rest,
    };
    format!("/{}", rest.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::path_of;

    #[test]
    fn a_link_gives_a_path() {
        for (url, path) in [
            (
                "https://example.com/servers/a%2Fb?x=1#top",
                "/servers/a%2Fb?x=1",
            ),
            ("HTTP://example.com:8080", "/"),
            ("https://example.com?x=1", "/?x=1"),
            ("meters://servers/nats-01", "/servers/nats-01"),
            ("meters:///servers", "/servers"),
            ("meters:servers", "/servers"),
            ("/servers", "/servers"),
        ] {
            assert_eq!(path_of(url), path, "{url}");
        }
    }
}
