//! The pane over the pages of a router. Only `nav_route` and `nav_routes` refer
//! to this.

use super::{NavItem, NavigationView, nav_factory_item, navigation_shell};
use crate::label::IntoTextSource;
use crate::router::Router;
use sagui_core::held::RcFn;
use sagui_core::tree::View;
use std::any::Any;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

type Covers = RcFn<dyn Fn(&dyn Any) -> bool>;

/// Where a destination goes, and which routes mark it.
#[derive(Clone)]
pub(super) struct Target {
    route: Rc<dyn Any>,
    covers: Covers,
}

/// `route` as the type the item was made with.
fn expect<R: 'static>(route: &dyn Any) -> &R {
    route
        .downcast_ref()
        .expect("the routes of nav_route, covers and the router are of one type")
}

/// A destination of [`nav_routes`] that goes to `route`, marked while the router
/// is there. It has the options of [`nav_item`](super::nav_item), and
/// [`covers`](NavItem::covers) for the routes under it.
///
/// ```
/// use sagui_widgets::nav_route;
/// #[derive(Clone, PartialEq)]
/// enum Route {
///     Servers,
///     Server(u32),
/// }
/// nav_route(Route::Servers, "Servers").covers(|route| matches!(route, Route::Server(_)));
/// ```
pub fn nav_route<R: PartialEq + 'static>(route: R, title: impl IntoTextSource) -> NavItem {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let key = format!("route-nav-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let mut item = nav_factory_item(key, title, |_| {
        panic!("an item of nav_route has no page of its own: give it to nav_routes")
    });
    let route = Rc::new(route);
    let own = route.clone();
    item.route = Some(Target {
        route,
        covers: RcFn::new(Rc::new(move |other| *expect::<R>(other) == *own)),
    });
    item
}

impl NavItem {
    /// Marks this item of [`nav_route`] also on the routes for which `covers`
    /// says so, such as the pages of one server under "Servers". Of the items
    /// that cover a route, the first is marked.
    ///
    /// # Panics
    ///
    /// On an item that `nav_route` did not make.
    #[inline(never)]
    pub fn covers<R: 'static>(mut self, covers: impl Fn(&R) -> bool + 'static) -> Self {
        let target = self
            .route
            .as_mut()
            .expect("covers is for the items of nav_route");
        let before = target.covers.clone();
        target.covers = RcFn::new(Rc::new(move |route| before(route) || covers(expect(route))));
        self
    }
}

/// A [`navigation_view`](super::navigation_view) over the pages of `router`: the
/// items go to their routes, the one that covers the current route is marked, and
/// `page` shows it, as in [`Router::view`].
///
/// The items are made with [`nav_route`], here and in
/// [`footer_items`](NavigationView::footer_items).
///
/// # Panics
///
/// When an item was not made by `nav_route`, or with a route of another type.
///
/// ```
/// use sagui_widgets::{label, nav_route, nav_routes, router};
/// #[derive(Clone, PartialEq)]
/// enum Route {
///     Home,
///     Settings,
/// }
/// let router = router(Route::Home);
/// let view = nav_routes(router, vec![nav_route(Route::Home, "Home")], |route| match route {
///     Route::Home => label("Welcome"),
///     Route::Settings => label("Settings"),
/// })
/// .footer_items(vec![nav_route(Route::Settings, "Settings")]);
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn nav_routes<R: Clone + PartialEq + 'static, V: View>(
    router: Router<R>,
    items: impl sagui_core::reactive::IntoReactive<Vec<NavItem>>,
    page: impl Fn(R) -> V + 'static,
) -> NavigationView {
    navigation_shell(
        items,
        move |items| {
            let current = router.current();
            items.iter().position(|item| {
                let target = item.route.as_ref();
                let target = target.expect("the items of nav_routes are made by nav_route");
                (target.covers)(&current)
            })
        },
        move |item| {
            if let Some(target) = &item.route {
                router.go(expect::<R>(&*target.route).clone());
            }
        },
        router.view(page),
    )
}
