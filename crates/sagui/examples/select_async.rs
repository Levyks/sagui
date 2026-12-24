//! A `select` over a source loaded with an async runtime, here tokio. The loader
//! runs on the UI thread and must not block, so it spawns; the `Reply` can be
//! answered from any task.

#[cfg(not(target_arch = "wasm32"))]
mod app {
    use sagui::{
        prelude::*,
        widgets::{Query, Reply, remote},
    };
    use std::time::Duration;
    use tokio::runtime::Handle;

    /// What a request to a server would be.
    pub async fn people(text: String, offset: usize) -> Result<(Vec<String>, bool), String> {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if text.contains('!') {
            return Err("The server did not like that".into());
        }
        let found: Vec<_> = (1..=80)
            .map(|n| format!("{text} person {n}"))
            .skip(offset)
            .take(30)
            .collect();
        let more = offset + found.len() < 80;
        Ok((found, more))
    }

    pub fn view(runtime: Handle) -> impl View {
        let owner = signal(None::<String>);
        let source = remote(move |query: Query, reply: Reply<String>| {
            runtime.spawn(async move {
                match people(query.text, query.offset).await {
                    Ok((found, more)) => reply.page(found, more),
                    Err(error) => reply.fail(error),
                }
            });
        })
        .page_size(30);
        col![
            select_of(source)
                .field_label("Owner")
                .placeholder("Search people")
                .search()
                .clearable()
                .selected(owner)
        ]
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
        .title("Select, async")
        .size(420, 480)
        .run(move || app::view(handle));
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(all(test, feature = "headless", not(target_arch = "wasm32")))]
mod tests {
    use super::app;
    use sagui::headless::TestApp;
    use std::time::{Duration, Instant};

    #[test]
    fn people_arrive_from_the_runtime() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .expect("a runtime");
        let handle = runtime.handle().clone();
        let mut ui = TestApp::builder()
            .size(420, 480)
            .mount(move || app::view(handle));
        ui.select("Owner").search("Ana");
        // The answer comes from another thread, in real time.
        let deadline = Instant::now() + Duration::from_secs(10);
        while ui
            .semantics()
            .iter()
            .all(|node| node.name() != "Ana person 1")
        {
            assert!(Instant::now() < deadline, "no answer");
            std::thread::sleep(Duration::from_millis(20));
            ui.run_tasks();
        }
        ui.select("Owner").choose("Ana person 2");
        ui.select("Owner").expect_value("Ana person 2");
    }
}
