//! `select` in its four common shapes: a searched local list, several choices as
//! chips, grouped items with descriptions, and a slow remote source that fails
//! now and then.

use sagui::{
    prelude::*,
    widgets::{Query, Reply, remote},
};
use std::{borrow::Cow, thread, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Plan {
    Free,
    Team,
    Business,
    Legacy,
}

impl Choice for Plan {
    type Key = Plan;

    fn key(&self) -> Plan {
        *self
    }

    fn label(&self) -> Cow<'_, str> {
        format!("{self:?}").into()
    }

    fn description(&self) -> Option<Cow<'_, str>> {
        Some(match self {
            Plan::Free => "One person".into(),
            Plan::Team => "Up to ten people".into(),
            Plan::Business => "Any number".into(),
            Plan::Legacy => "No longer sold".into(),
        })
    }

    fn disabled(&self) -> bool {
        *self == Plan::Legacy
    }
}

const COUNTRIES: [(&str, &str); 8] = [
    ("Americas", "Brazil"),
    ("Americas", "Canada"),
    ("Americas", "Chile"),
    ("Europe", "Austria"),
    ("Europe", "Germany"),
    ("Europe", "Portugal"),
    ("Asia", "Japan"),
    ("Asia", "Vietnam"),
];

const PAGE: usize = 30;

/// The people a server would hold.
fn people(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    ["Ana", "Bruno", "Carla", "Davi", "Elisa", "Fabio", "Gil"]
        .iter()
        .flat_map(|name| (1..=20).map(move |n| format!("{name} {n}")))
        .filter(|person| person.to_lowercase().contains(&text))
        .collect()
}

fn answer(query: &Query, reply: Reply<String>) {
    let found = people(&query.text);
    let page: Vec<_> = found
        .iter()
        .skip(query.offset)
        .take(PAGE)
        .cloned()
        .collect();
    reply.page_of(page, found.len());
}

/// A slow server on a thread of its own, failing every fourth request. The
/// reply can be sent from any thread.
fn slow_server() -> impl Fn(Query, Reply<String>) + 'static {
    let requests = std::cell::Cell::new(0u32);
    move |query, reply| {
        requests.set(requests.get() + 1);
        let fails = requests.get().is_multiple_of(4);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(700));
            if fails {
                reply.fail("The server did not answer");
            } else {
                answer(&query, reply);
            }
        });
    }
}

struct State {
    country: Signal<Option<&'static str>>,
    tags: Signal<Vec<String>>,
    plan: Signal<Option<Plan>>,
    owner: Signal<Option<String>>,
}

impl State {
    fn new() -> Self {
        Self {
            country: signal(None),
            tags: signal(vec!["design".to_owned()]),
            plan: signal(Some(Plan::Team)),
            owner: signal(None),
        }
    }
}

fn build<L>(state: &State, load: L) -> impl View + use<L>
where
    L: Fn(Query, Reply<String>) + 'static,
{
    let tags = signal(
        ["design", "docs", "infra", "research", "support"]
            .map(str::to_owned)
            .to_vec(),
    );
    let State {
        country,
        tags: chosen,
        plan,
        owner,
    } = *state;
    let person = remote(load).page_size(PAGE);
    col![
        select(signal(COUNTRIES.to_vec()), |c| c.1)
            .label(|c| c.1)
            .group_by(|c| c.0)
            .field_label("Country")
            .placeholder("Choose a country")
            .search()
            .clearable()
            .selected(country),
        select_of(tags)
            .field_label("Tags")
            .placeholder("Add tags")
            .search()
            .select_all()
            .allow_custom(|text| Some(text.to_owned()))
            .selected_many(chosen)
            .on_change(move |picked: Vec<String>| {
                for tag in picked {
                    if !tags.with(|all| all.contains(&tag)) {
                        tags.update(|all| all.push(tag));
                    }
                }
            }),
        select_of(signal(vec![
            Plan::Free,
            Plan::Team,
            Plan::Business,
            Plan::Legacy,
        ]))
        .field_label("Plan")
        .selected(plan),
        select_of(person)
            .field_label("Owner")
            .placeholder("Search people")
            .search()
            .clearable()
            .selected(owner),
    ]
    .gap(16)
    .padding(24)
}

fn main() {
    App::new()
        .title("Select")
        .size(420, 560)
        .run(|| build(&State::new(), slow_server()));
}

#[cfg(all(test, feature = "headless"))]
mod tests {
    use super::*;
    use sagui::{core::event::Key, core::event::Modifiers, headless::TestApp};
    use std::{cell::RefCell, rc::Rc};

    type Requests = Rc<RefCell<Vec<(Query, Reply<String>)>>>;

    fn app() -> (TestApp, State, Requests) {
        let requests: Requests = Rc::default();
        let log = requests.clone();
        let mut state = None;
        let ui = TestApp::builder().size(420, 700).mount(|| {
            let made = State::new();
            let view = build(&made, move |query, reply| {
                log.borrow_mut().push((query, reply));
            });
            state = Some(made);
            view
        });
        (ui, state.expect("mounted"), requests)
    }

    fn escape(ui: &mut TestApp) {
        ui.press_key(Key::Escape, Modifiers::empty());
    }

    #[test]
    fn a_country_is_searched_and_cleared() {
        let (mut ui, state, _) = app();
        ui.select("Country").search("port").choose("Portugal");
        assert_eq!(state.country.get(), Some("Portugal"));
        ui.button("Clear").click();
        assert_eq!(state.country.get(), None);
    }

    #[test]
    fn tags_are_chosen_created_and_removed() {
        let (mut ui, state, _) = app();
        ui.select("Tags").choose("infra");
        ui.select("Tags").search("legal").choose("Create “legal”");
        escape(&mut ui);
        ui.select("Tags")
            .expect_values(&["design", "infra", "legal"])
            .remove("design");
        assert_eq!(state.tags.get(), ["infra", "legal"]);
    }

    #[test]
    fn a_retired_plan_cannot_be_chosen() {
        let (mut ui, state, _) = app();
        ui.select("Plan").open();
        let legacy = ui
            .by_role(sagui::headless::Role::ListBoxOption)
            .name("Legacy")
            .bounds();
        ui.click_at(legacy.center());
        assert_eq!(state.plan.get(), Some(Plan::Team));
    }

    #[test]
    fn an_owner_comes_from_the_server_after_a_failure() {
        let (mut ui, state, requests) = app();
        ui.select("Owner").search("carla 1");
        let (query, reply) = requests.borrow_mut().pop().expect("a search");
        assert_eq!(query.text, "carla 1");
        reply.fail("The server did not answer");
        ui.run_tasks();
        ui.expect_text("The server did not answer");
        ui.button("Retry").click();
        let (query, reply) = requests.borrow_mut().pop().expect("a retry");
        answer(&query, reply);
        ui.run_tasks();
        ui.select("Owner").choose("Carla 12");
        assert_eq!(state.owner.get().as_deref(), Some("Carla 12"));
    }
}
