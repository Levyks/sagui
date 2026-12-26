//! A shopping list for a phone: destinations along the bottom, pages that slide
//! over each other, rows that swipe, and a sheet to add things.
use sagui::{icons, prelude::*};

#[derive(Clone, PartialEq)]
struct Item {
    id: u32,
    name: String,
    amount: u32,
    bought: bool,
}

struct Recipe {
    name: &'static str,
    minutes: u32,
    needs: &'static [&'static str],
    how: &'static str,
}

static RECIPES: [Recipe; 3] = [
    Recipe {
        name: "Moqueca",
        minutes: 45,
        needs: &["White fish", "Coconut milk", "Peppers", "Palm oil", "Coriander"],
        how: "Lay the fish over the sliced peppers, pour in the coconut milk and let it simmer. Finish with palm oil and coriander.",
    },
    Recipe {
        name: "Bean soup",
        minutes: 60,
        needs: &["Black beans", "Onion", "Garlic", "Bay leaves"],
        how: "Cook the beans with the bay leaves. Fry the onion and garlic, add them, and mash a ladle of beans to thicken it.",
    },
    Recipe {
        name: "Cheese bread",
        minutes: 35,
        needs: &["Cassava starch", "Milk", "Eggs", "Cured cheese"],
        how: "Scald the starch with hot milk, knead in the eggs and the cheese, roll small balls and bake until golden.",
    },
];

#[derive(Clone, Copy)]
struct Shopping {
    items: Signal<Vec<Item>>,
    pages: Pages,
    adding: Signal<bool>,
    messages: Toasts,
}

pub fn view() -> impl View {
    let start = [
        ("Coffee", 1, false),
        ("Bananas", 6, false),
        ("Rice", 2, false),
        ("Olive oil", 1, true),
        ("Tomatoes", 4, false),
    ];
    let app = Shopping {
        items: signal(
            (1..)
                .zip(start)
                .map(|(id, (name, amount, bought))| Item {
                    id,
                    name: name.into(),
                    amount,
                    bought,
                })
                .collect(),
        ),
        pages: Pages::new(),
        adding: signal(false),
        messages: toasts(),
    };
    page_stack(
        app.pages,
        navigation_view(
            signal(0),
            vec![
                // Above the bar, so that a message never covers it.
                nav_item("List", toast_host(app.messages, app.list()))
                    .icon(icons::LIST_CHECKS),
                nav_item("Recipes", toast_host(app.messages, app.recipes()))
                    .icon(icons::BOOKMARK),
            ],
        )
        .display_mode(PaneDisplayMode::LeftMinimal)
        .bottom_bar(),
    )
}

impl Shopping {
    fn add(self, name: &str) {
        self.items.update(|items| {
            match items.iter_mut().find(|item| item.name == name) {
                Some(item) => item.bought = false,
                None => {
                    let id = items.iter().map(|item| item.id).max().unwrap_or(0) + 1;
                    let name = name.to_owned();
                    items.push(Item { id, name, amount: 1, bought: false });
                }
            }
        });
    }

    fn change(self, id: u32, change: impl Fn(&mut Item)) {
        self.items.update(|items| {
            items.iter_mut().filter(|item| item.id == id).for_each(change)
        });
    }

    fn delete(self, id: u32) {
        let before = self.items.get();
        self.items.update(|items| items.retain(|item| item.id != id));
        self.messages
            .show("Deleted")
            .action("Undo", move || self.items.set(before.clone()));
    }

    fn list(self) -> impl View {
        let left =
            move || self.items.with(|items| items.iter().filter(|i| !i.bought).count());
        col![
            row![
                col![
                    text("Shopping").title(),
                    text(move || format!("{} to buy", left())).muted(),
                ]
                .flex(1),
                icon_button(icons::PLUS, "Add")
                    .primary()
                    .on_click(move || self.adding.set(true)),
            ]
            .align(Alignment::Center)
            .padding(16),
            virtual_list(self.items, move |item| self.row(item))
                .key(|item| item.id)
                .accessible_label("Shopping list")
                .flex(1),
            bottom_sheet(self.adding, move || self.add_form()).title("Add to the list"),
        ]
        .stretch()
    }

    fn row(self, item: Row<Item>) -> impl View {
        let id = item.with(|item| item.id);
        let bought = Binding::new(
            move || item.with(|item| item.bought),
            move |bought| self.change(id, |item| item.bought = bought),
        );
        swipe_actions(
            row![
                checkbox(move || item.with(|item| item.name.clone()), bought).flex(1),
                text(move || item.with(|item| format!("× {}", item.amount))).muted(),
            ]
            .align(Alignment::Center)
            .padding(Insets::uniform_xy(16.0, 4.0)),
        )
        .leading([swipe_action("One more", move || {
            self.change(id, |item| item.amount += 1)
        })
        .icon(icons::PLUS)])
        .trailing([swipe_action("Delete", move || self.delete(id))
            .icon(icons::TRASH_2)
            .danger()])
    }

    fn add_form(self) -> impl View {
        let name = signal(String::new());
        form![text_input(name).label("What").required(), submit_button("Add"),]
            .gap(16)
            .on_submit(move || {
                self.add(name.get().trim());
                self.adding.set(false);
            })
    }

    fn recipes(self) -> impl View {
        let cards = RECIPES.iter().map(|recipe| {
            button(recipe.name)
                .content(
                    row![
                        col![
                            text(recipe.name).heading(),
                            text(format!("{} minutes", recipe.minutes)).muted(),
                        ]
                        .flex(1),
                        icon(icons::CHEVRON_RIGHT).muted(),
                    ]
                    .align(Alignment::Center),
                )
                .on_click(move || {
                    self.pages.push(recipe.name, move || self.recipe(recipe))
                })
                .boxed()
        });
        scroll(
            col![
                text("Recipes").title(),
                vstack(cards.collect::<Vec<_>>()).gap(10).stretch()
            ]
            .gap(16)
            .padding(16)
            .stretch(),
        )
    }

    fn recipe(self, recipe: &'static Recipe) -> impl View {
        let needs = recipe.needs.iter().map(|need| text(format!("•  {need}")).boxed());
        scroll(
            col![
                text(recipe.how).wrap(),
                text("You need").heading(),
                vstack(needs.collect::<Vec<_>>()).gap(6),
                button("Add all to the list").primary().on_click(move || {
                    recipe.needs.iter().for_each(|need| self.add(need));
                    self.pages.pop();
                    self.messages.success(format!("Added what {} needs", recipe.name));
                }),
            ]
            .gap(16)
            .padding(16)
            .stretch(),
        )
    }
}
