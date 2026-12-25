# Routes

A router says which page the application is on, as a value of your own, and keeps
a history to go back and forward in. Use it when pages link to one another: a
list of servers, one server, its connections, and back. For a fixed set of pages
behind a side pane, `navigation_view` is enough, and for pages that only open over
one another, `page_stack`. See [navigation and feedback](navigation-and-feedback.md).

## The router

```rust
#[derive(Clone, PartialEq)]
enum Route {
    Overview,
    Servers,
    Server(String),
}

let router = router(Route::Overview);

router.view(move |route| match route {
    Route::Overview => overview(router).boxed(),
    Route::Servers => servers(router).boxed(),
    Route::Server(name) => server(router, name).boxed(),
})
```

Make the router once, outside the views that come and go. A copy refers to the
same router, so pass it on to whoever navigates.

| Call | What it does |
|---|---|
| `router.go(route)` | opens a page after the current one; nothing if it is the current one |
| `router.replace(route)` | opens a page instead of the current one |
| `router.back()`, `router.forward()` | moves through the history |
| `router.current()` | the route on show, which a view or memo follows |
| `router.can_go_back()`, `router.can_go_forward()` | for buttons of your own |

`go` forgets the pages that were ahead.

`link("nats-01", router, Route::Server("nats-01".into()))` is a link: it works by
pointer and with Enter, and screen readers announce it as one.

## What a page keeps

The pages of the history stay as they were left, out of sight: scroll positions,
drafts, selections and everything else they hold. A hidden page takes no focus, no
shortcuts, is not read by screen readers and is not laid out. Its effects and
timers go on running.

The 10 pages seen last are kept, or as many as `.keep(pages)` says. Older ones are
built again, at the top, when they are returned to, and so is a page that was
replaced. What must survive that belongs outside the page: in a signal of the
application, or in the route itself, such as a filter.

Coming back gives the focus to the control that had it.

## Back

Back, Alt+Left, Alt+Right and the back and forward buttons of a mouse move through
the history, wherever in the window the focus is. One press does one thing, the
innermost first: an open menu or dialog closes, then a `page_stack` inside the
page goes back, then the router. On Android, Back on the first page leaves the
application.

A text field that uses Alt+Left itself, as on a Mac, keeps it.

## Unsaved changes

A guard is asked before a page is left. Made while a page is built, it is for that
page and goes with it; made elsewhere, it is asked about every change.

```rust
let asking = signal(None::<Leaving<Route>>);
router.guard(move |leaving| {
    if !dirty.get() {
        return true;
    }
    asking.set(Some(leaving));
    false
});
```

Show a dialog while `asking` holds something, and call `proceed()` on it if the
user chooses to leave. To stay, drop it. It does nothing once the router has moved
on or has asked again.

A guard is asked about changes of page only. Closing the window, or reloading or
closing the browser tab, does not ask.

## Paths

To be reached from outside, a route is written as a path and read back:

```rust
impl RoutePath for Route {
    fn to_path(&self) -> String {
        match self {
            Route::Overview => "/".into(),
            Route::Servers => "/servers".into(),
            Route::Server(name) => PathParts::new(["servers", name]).to_string(),
            Route::NotFound(path) => path.clone(),
        }
    }

    fn from_path(path: &str) -> Option<Self> {
        match PathParts::parse(path).segments()[..] {
            [] => Some(Route::Overview),
            ["servers"] => Some(Route::Servers),
            ["servers", name] => Some(Route::Server(name.into())),
            _ => None,
        }
    }
}
```

Then hand the router to the application:

```rust
App::new()
    .routes(router, |path| Route::NotFound(path.into()))
    .run(app)
```

The function given to `routes` answers the paths that no route has. `PathParts`
encodes and decodes segments and query parameters: `.with("tab", "2")` writes one
and `.get("tab")` reads it. Segments that are `.` or `..` do not survive a
browser's address. An application that does not call `routes` carries none of this.

## In a browser

The address follows the route. Back and Forward of the browser, a reload and a
pasted address work, and a click on a link with Ctrl, Command or the middle button
opens a new tab.

The web server must answer every path with `index.html`, or a reload of
`/servers/nats-01` finds nothing. Load the scripts with addresses from the root
(`/app.js`, not `app.js`). An application in a folder of a site says so in its
page, and the paths are then under it:

```html
<base href="/console/">
```

After a reload the pages before are built again when they are returned to.

## On Android

A link that opens the application goes to its route. Name the addresses it takes
in `AndroidManifest.xml`, inside the activity:

```xml
<intent-filter>
    <action android:name="android.intent.action.VIEW" />
    <category android:name="android.intent.category.DEFAULT" />
    <category android:name="android.intent.category.BROWSABLE" />
    <data android:scheme="meters" />
</intent-filter>
```

Of an `http` or `https` address the path is what follows the host:
`https://example.com/servers/a` is `/servers/a`. Of a scheme of your own it is all
that follows `://`: `meters://servers/a` is `/servers/a`. For web addresses of your
own to open the application without asking, see Android's App Links.

Any application can send such a link, so a route alone should not do anything that
cannot be undone.

## On the desktop

The first argument that starts with `/` is the page to start on, as in
`meters /servers/nats-01`. An argument that names a file or folder that exists, and
is no route, is left alone.

With `App::single_instance`, the path given to a second start opens in the running
window, and the handler is told of the arguments as always.
