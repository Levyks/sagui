//! Windows opened by `Cx::open_window`.

use crate::WinitAppHandler;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
use crate::extra::Moment;
use crate::host_window::HostWindow;
#[cfg(not(target_arch = "wasm32"))]
use crate::input::OsClipboard;
use crate::sys::dpi::LogicalSize;
use crate::sys::event_loop::ActiveEventLoop;
use crate::sys::window::{Icon, Window};
use sagui_core::tree::NewWindowRequest;
use std::sync::Arc;

/// Once, however often it is asked.
#[cfg(target_arch = "wasm32")]
fn warn_one_window() {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let text = "sagui: an application in a browser has one window; use a dialog instead";
        web_sys::console::warn_1(&text.into());
    }
}

impl WinitAppHandler {
    #[inline(never)]
    pub(crate) fn spawn_secondary_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        req: NewWindowRequest,
    ) {
        // A page has one canvas, and a second would be in no document.
        if cfg!(target_arch = "wasm32") {
            #[cfg(target_arch = "wasm32")]
            warn_one_window();
            return;
        }
        let mut tree = self.main.tree.new_child_tree();
        let assumed = self.active_backend();
        tree.set_text_measurer(
            assumed.create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone()),
        );
        tree.set_theme(self.main.tree.theme());
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(clip) = arboard::Clipboard::new() {
            tree.set_clipboard(OsClipboard(clip));
        }
        let root_id = tree.mount(req.builder);
        tree.set_root(root_id);

        let mut attrs = Window::default_attributes()
            .with_title(&req.title)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(req.size.width, req.size.height));
        if let Some((rgba, w, h)) = self.icon_rgba.as_ref()
            && let Ok(icon) = Icon::from_rgba(rgba.clone(), *w, *h)
        {
            attrs = attrs.with_window_icon(Some(icon));
        }
        attrs = crate::identity::name_window(attrs, self.app_id());
        let title_theme = self.native_theme(tree.theme().dark);
        attrs = attrs.with_theme(title_theme);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if let Some(name) = &req.remember {
            crate::extra::tell(
                &mut self.identity,
                &mut Moment::Make {
                    name: Some(name),
                    attrs: &mut attrs,
                    event_loop,
                    min: None,
                    max: None,
                },
            );
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        self.read_system_theme(event_loop);
        tree.set_theme(self.main.tree.theme());
        let window = Arc::new(window);
        #[cfg(feature = "a11y")]
        let a11y_adapter =
            crate::access::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone());
        window.set_ime_allowed(true);
        let phys = window.inner_size();
        let Some(renderer) =
            self.create_renderer_resolved(window.clone(), phys.width.max(1), phys.height.max(1))
        else {
            return;
        };
        self.name_backend(&mut tree, assumed);
        self.show(&window, false);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if req.remember.is_some() {
            crate::extra::tell(&mut self.identity, &mut Moment::Made(&window));
        }
        window.request_redraw();
        let mut it = HostWindow::new(tree, req.title);
        it.window = Some(window);
        it.renderer = Some(renderer);
        it.title_theme = title_theme;
        #[cfg(feature = "a11y")]
        {
            it.a11y_adapter = Some(a11y_adapter);
        }
        self.secondary_windows.push(it);
    }
}
