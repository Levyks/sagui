//! `load`, `task` and a stream with tokio: the application hands sagui a way to
//! start a future, and the answers come back to the UI thread by themselves.

#[cfg(not(target_arch = "wasm32"))]
mod app {
    use sagui::prelude::*;
    use std::time::Duration;

    /// What a request to a server would be.
    async fn server(id: u32) -> Result<String, String> {
        tokio::time::sleep(Duration::from_millis(300)).await;
        match id {
            3 => Err("Server 3 does not answer".into()),
            _ => Ok(format!("Server {id} is running")),
        }
    }

    pub fn view() -> impl View {
        let selected = signal(1);
        let status = load(move || {
            let id = selected.get(); // a change loads again
            server(id)
        });
        let restart = task(move |()| async {
            tokio::time::sleep(Duration::from_millis(500)).await;
            Ok::<_, String>(())
        })
        .on_success(move |()| status.refresh());
        col![
            row![
                button("Next server").on_click(move || selected.update(|id| *id += 1)),
                button("Refresh").on_click(move || status.refresh()),
                button("Restart").action(restart),
            ]
            .gap(8),
            status.view(|text| label(text)),
        ]
        .gap(12)
        .padding(24)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use sagui::prelude::*;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_time()
        .build()
        .expect("a runtime");
    let handle = runtime.handle().clone();
    App::new()
        .title("Load, async")
        .size(420, 240)
        .spawner(move |future| {
            handle.spawn(future);
        })
        .run(app::view);
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(all(test, feature = "headless", not(target_arch = "wasm32")))]
mod tests {
    use super::app;
    use sagui::{headless::TestApp, prelude::*};
    use std::time::{Duration, Instant};

    #[test]
    fn the_answer_arrives_from_the_runtime() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .expect("a runtime");
        let handle = runtime.handle().clone();
        let _app = App::new().spawner(move |future| {
            handle.spawn(future);
        });
        let mut ui = TestApp::builder().size(420, 240).mount(app::view);
        // The answer comes from another thread, in real time.
        let deadline = Instant::now() + Duration::from_secs(10);
        while ui
            .semantics()
            .iter()
            .all(|node| node.name() != "Server 1 is running")
        {
            assert!(Instant::now() < deadline, "no answer");
            std::thread::sleep(Duration::from_millis(20));
            ui.run_tasks();
        }
    }
}
