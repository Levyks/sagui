//! Lets the inspector on a computer look at the window and use it, through adb. Only in
//! builds with debug assertions.

use crate::encode::Encoder;
use crate::host::{Host, Pointer};
use sagui_core::event::MouseButton;
use sagui_core::geometry::Point;
use sagui_core::render::{RenderCommand, RenderList};
use sagui_core::touch::TouchPhase;
use sagui_core::tree::UiTree;
use sagui_inspect::problems::Pixels;
use sagui_inspect::protocol::WindowInfo;
use sagui_inspect::server::{Connector, Window};

pub struct Inspector {
    pub connector: Connector,
    /// The press that picked a widget is over with its release.
    pub swallow: bool,
}

/// Draws the commands of a frame of this width and height in pixels: red, green, blue and
/// opacity of each.
pub type Draw<'a> = &'a dyn Fn(&[u32], u32, u32) -> Option<Vec<u8>>;

impl Host {
    /// Answers what inspectors ask.
    pub fn serve(&mut self, draw: Draw<'_>) {
        let Some(mut inspector) = self.inspector.take() else {
            return;
        };
        let (clear, text) = (self.background, self.text.clone());
        let scale = self.tree.dpi_scale();
        let view = self.tree.viewport();
        let info = WindowInfo {
            title: self.title.clone(),
            width: view.width,
            height: view.height,
            scale,
            dark: self.tree.theme().dark,
            focused: true,
            maximized: false,
            minimized: false,
            renderer: self.tree.backend_name().unwrap_or("").to_owned(),
        };
        let picture = move |tree: &mut UiTree, marks: &[RenderCommand]| {
            let view = tree.viewport();
            let (width, height) = (
                (view.width * scale).round() as u32,
                (view.height * scale).round() as u32,
            );
            if width == 0 || height == 0 {
                return None;
            }
            let mut frame = RenderList::new();
            frame.push(RenderCommand::FillRect {
                rect: sagui_core::geometry::Rect::from_origin_size(Point::ORIGIN, view),
                brush: clear.unwrap_or(tree.theme().colors.window).into(),
            });
            let mut list = RenderList::new();
            tree.paint(&mut list);
            for command in list.commands().iter().chain(marks) {
                frame.push(command.clone());
            }
            // One of its own, since the view's painter is told of each image once.
            let mut encoder = Encoder::new(text.clone());
            let rgba = draw(encoder.encode(&frame, scale, None), width, height)?;
            Some((
                Pixels {
                    width,
                    height,
                    scale,
                    rgba,
                },
                None,
            ))
        };
        let after = inspector.connector.answer(&mut [Window {
            key: 0,
            info,
            tree: &mut self.tree,
            picture: Box::new(picture),
        }]);
        self.inspector = Some(inspector);
        if after.redraw || !after.touched.is_empty() {
            self.tree.invalidate_all_paint();
        }
    }

    /// The outline of the picked widget, and the end of a frame.
    pub(crate) fn mark(&mut self) {
        if let Some(inspector) = &mut self.inspector {
            inspector.connector.drew();
            for mark in inspector.connector.marks(0, &self.tree) {
                self.list.push(mark);
            }
        }
    }

    pub(crate) fn picking(&self) -> bool {
        self.inspector
            .as_ref()
            .is_some_and(|i| i.connector.picking())
    }

    pub(crate) fn stop_picking(&mut self) -> bool {
        let picking = self.picking();
        if let Some(inspector) = self.inspector.as_mut().filter(|_| picking) {
            inspector.connector.stop_picking();
            self.tree.invalidate_all_paint();
        }
        picking
    }

    fn point_at(&mut self, pos: Point) {
        if let Some(inspector) = &mut self.inspector
            && inspector.connector.point_at(0, &self.tree, pos)
        {
            self.tree.invalidate_all_paint();
        }
    }

    fn take(&mut self) {
        if let Some(inspector) = &mut self.inspector {
            inspector.connector.take();
            self.tree.invalidate_all_paint();
        }
    }

    /// While picking, a finger shows what is under it and takes that when it is lifted.
    pub(crate) fn picks_by_touch(&mut self, phase: TouchPhase, pos: Point) -> bool {
        if !self.picking() {
            return false;
        }
        match phase {
            TouchPhase::Started | TouchPhase::Moved => self.point_at(pos),
            TouchPhase::Ended => {
                self.point_at(pos);
                self.take();
            }
            TouchPhase::Cancelled => {}
        }
        true
    }

    pub(crate) fn picks_by_pointer(&mut self, event: Pointer, pos: Point) -> bool {
        let swallow = self
            .inspector
            .as_mut()
            .is_some_and(|i| matches!(event, Pointer::Up(_)) && std::mem::take(&mut i.swallow));
        if swallow || !self.picking() {
            return swallow;
        }
        match event {
            Pointer::Move => self.point_at(pos),
            Pointer::Down(button) => {
                self.point_at(pos);
                if button == MouseButton::Left {
                    self.take();
                } else {
                    self.stop_picking();
                }
                if let Some(inspector) = &mut self.inspector {
                    inspector.swallow = true;
                }
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::tests::host;
    use sagui_core::reactive::signal;
    use sagui_inspect::job::Job;
    use sagui_inspect::protocol::{Action, Op, Reply, Request};
    use sagui_widgets::button;
    use std::cell::Cell;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    fn ask(host: &mut Host, jobs: &Sender<Job>, op: Op) -> Reply {
        let (send, answer) = channel();
        let request = Request {
            id: 1,
            window: None,
            from: 1,
            op,
        };
        let _ = jobs.send(Job {
            request,
            answer: Box::new(move |reply| {
                let _ = send.send(reply);
            }),
        });
        let asked = Cell::new((0, 0));
        host.serve(&|words, width, height| {
            assert!(!words.is_empty());
            asked.set((width, height));
            Some(vec![255; (width * height * 4) as usize])
        });
        if asked.get().0 > 0 {
            assert_eq!(asked.get(), (800, 1600));
        }
        answer.try_recv().expect("an answer")
    }

    #[test]
    fn a_window_is_used_and_picked_by_touch() {
        let presses = signal(0);
        let mut host = host(move || button("Go").on_click(move || presses.update(|n| *n += 1)));
        let (jobs, receive) = channel();
        host.inspector = Some(Inspector {
            connector: Connector::over(receive, "test".into()),
            swallow: false,
        });
        let go = || Some("Go".to_owned());
        let act = Op::Act {
            target: go(),
            action: Action::Click,
        };
        assert!(matches!(ask(&mut host, &jobs, act), Reply::Changes { .. }));
        assert_eq!(presses.get(), 1);
        let shot = Op::Shot {
            target: None,
            mark: false,
            still: false,
        };
        assert!(
            matches!(ask(&mut host, &jobs, shot), Reply::Picture(p) if (p.width, p.height) == (800, 1600))
        );

        ask(&mut host, &jobs, Op::Pick { on: true });
        // Back ends picking before it leaves the application.
        assert!(!host.back());
        assert!(!host.picking());
        ask(&mut host, &jobs, Op::Pick { on: true });
        let Reply::Tree { items } = ask(
            &mut host,
            &jobs,
            Op::Tree {
                under: None,
                full: false,
            },
        ) else {
            panic!("no tree");
        };
        let item = items.iter().find(|i| i.name == "Go").unwrap();
        let [x0, y0, x1, y1] = item.bounds;
        let at = Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        host.touch(TouchPhase::Started, 0, at, Duration::from_millis(100));
        host.touch(TouchPhase::Ended, 0, at, Duration::from_millis(150));
        assert_eq!(presses.get(), 1, "picking pressed the button");
        let Reply::Status(status) = ask(&mut host, &jobs, Op::Status) else {
            panic!("no status");
        };
        assert_eq!(status.selected.as_ref(), Some(&item.id));
        assert!(!status.picking);
    }
}
