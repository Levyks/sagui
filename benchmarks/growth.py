#!/usr/bin/env python3
"""What one more page costs in binary size, by kind of page.

Generates applications with 1 and N different pages, builds them, and prints
the bytes each further page adds:

    python benchmarks/growth.py            # Cargo's stock release and fat LTO
    python benchmarks/growth.py --pages 20 --profiles repo --kinds form

"repo" is this repository's release profile (fat LTO), "stock" is Cargo's own
and "abort" is Cargo's with panic = "abort".

Everything is generated and built under target/growth.
"""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "target" / "growth"
EXE = ".exe" if os.name == "nt" else ""
FEATURES = ["winit", "locale-en"] + (["gdi"] if os.name == "nt" else [])

# `@` stands for the number of the page.
STATIC = """
fn page@() -> AnyView {
    let n = signal(0u32);
    let on = signal(false);
    col![
        text("Page @ title").title(),
        text("Page @ says something about topic @.").wrap(),
        row![text("Count @"), text(move || format!("@: {}", n.get()))].gap(8),
        checkbox("Option @", on),
        row![
            button("Add @").on_click(move || n.update(|v| *v += 1)),
            button("Reset @").on_click(move || { n.set(0); on.set(false); }),
        ].gap(8),
        text(move || String::from(if on.get() { "Enabled @" } else { "Disabled @" })).caption(),
    ].gap(12).boxed()
}
"""

FORM = """
#[derive(Clone, PartialEq)]
struct Data@ { name@: String, mail@: String, count@: f64, on@: bool }
fn page@() -> AnyView {
    let d = signal(Data@ { name@: String::new(), mail@: String::new(), count@: 1.0, on@: false });
    let role = signal(None::<&'static str>);
    let status = signal(String::from("Form @"));
    form![
        text("Form @").title(),
        text_input(field!(d.name@)).label("Name @").required().placeholder("Full name"),
        text_input(field!(d.mail@)).label("Mail @")
            .validate(|s| if s.contains('@') { Ok(()) } else { Err("Mail @ is wrong") }),
        field("Role @", select(signal(vec!["A@", "B@", "C@"]), |s| *s).label(|s| s).selected(role)),
        number_input(field!(d.count@)).range(1, 50).label("Count @"),
        checkbox("Keep @", field!(d.on@)),
        row![spacer(), submit_button("Save @")].gap(8).fill_width(),
        text(status).caption(),
    ]
    .gap(12)
    .on_submit(move || status.set(format!("Saved @ {}", d.with(|d| d.name@.clone()))))
    .boxed()
}
"""

ROW_TYPE = "struct Row@ { id: u32, name@: String, city@: String, total@: f64 }\n"

TABLE = """
fn page@() -> AnyView {
    let rows = signal((0..20u32).map(|k| Row$ {
        id: k, name$: format!("N@ {k}"), city$: format!("C{k}"), total$: f64::from(k),
    }).collect::<Vec<_>>());
    let picked = signal(None::<u32>);
    col![
        text("Table @").title(),
        table(rows, |r| r.id)
            .columns([
                Column::text("Name @", |r: &Row$| &r.name$).sortable(true),
                Column::text("City @", |r: &Row$| &r.city$),
                Column::number("Total @", |r: &Row$| r.total$).sortable(true),
            ])
            .selected(picked)
            .height(300),
        text(move || format!("@ {:?}", picked.get())).caption(),
    ].gap(12).boxed()
}
"""

LIST = """
fn page@() -> AnyView {
    let rows = signal((0..20u32).map(|k| Row@ {
        id: k, name@: format!("N@ {k}"), city@: format!("C{k}"), total@: f64::from(k),
    }).collect::<Vec<_>>());
    let picked = signal(None::<u32>);
    col![
        text("List @").title(),
        list(rows, |r| r.id).label(|r| &r.name@).selected(picked).height(300),
        text(move || format!("@ {:?}", picked.get())).caption(),
    ].gap(12).boxed()
}
"""

TREE = """
fn page@() -> AnyView {
    let rows = signal((0..20u32).map(|k| Row@ {
        id: k, name@: format!("N@ {k}"), city@: format!("C{k}"), total@: f64::from(k),
    }).collect::<Vec<_>>());
    let picked = signal(None::<u32>);
    col![
        text("Tree @").title(),
        tree(rows, |r| r.id).label(|r| &r.name@).selected(picked).height(300),
        text(move || format!("@ {:?}", picked.get())).caption(),
    ].gap(12).boxed()
}
"""

SELECT = """
fn page@() -> AnyView {
    let rows = signal((0..20u32).map(|k| Row@ {
        id: k, name@: format!("N@ {k}"), city@: format!("C{k}"), total@: f64::from(k),
    }).collect::<Vec<_>>());
    let picked = signal(None::<u32>);
    col![
        text("Select @").title(),
        select(rows, |r| r.id).label(|r| &r.name@).selected(picked),
        text(move || format!("@ {:?}", picked.get())).caption(),
    ].gap(12).boxed()
}
"""


def numbered(template, i, of=None):
    return template.replace("$", str(i if of is None else of)).replace("@", str(i))


def page(kind, i):
    if kind == "static":
        return numbered(STATIC, i)
    if kind == "form":
        return numbered(FORM, i)
    if kind == "table-same-type":
        head = numbered(ROW_TYPE, 0) if i == 0 else ""
        return head + numbered(TABLE, i, of=0)
    template = {"table": TABLE, "list": LIST, "tree": TREE, "select": SELECT}[kind]
    return numbered(ROW_TYPE, i) + numbered(template, i)


KINDS = ["static", "form", "table-same-type", "table", "list", "tree", "select"]


def program(kind, pages):
    body = "".join(page(kind, i) for i in range(pages))
    names = ", ".join(f"page{i}" for i in range(pages))
    return f"""#![windows_subsystem = "windows"]
#![allow(dead_code)]
use sagui::prelude::*;
{body}
fn main() {{
    const PAGES: [fn() -> AnyView; {pages}] = [{names}];
    let at = signal(0usize);
    App::new().title("growth").size(700, 600).run(move || col![
        button("Next").on_click(move || at.update(|v| *v = (*v + 1) % PAGES.len())),
        dyn_view(move || at.get(), move |i: &usize| PAGES[*i]()),
    ].gap(12).padding(16));
}}
"""


def generate(kinds, pages):
    shutil.rmtree(OUT / "src", ignore_errors=True)
    (OUT / "src" / "bin").mkdir(parents=True, exist_ok=True)
    features = ", ".join(f'"{f}"' for f in FEATURES)
    facade = (ROOT / "crates" / "sagui").as_posix()
    (OUT / "Cargo.toml").write_text(
        f"""[package]
name = "growth"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
sagui = {{ path = "{facade}", default-features = false, features = [{features}] }}

[profile.release]
lto = "fat"
codegen-units = 1
strip = true

[profile.stock]
inherits = "release"
lto = false
codegen-units = 16
strip = false

[profile.abort]
inherits = "stock"
panic = "abort"
""",
        encoding="utf-8",
    )
    if (ROOT / "Cargo.lock").exists():
        shutil.copy(ROOT / "Cargo.lock", OUT / "Cargo.lock")
    names = []
    for kind in kinds:
        for count in (1, pages):
            name = f"{kind.replace('-', '_')}_{count}"
            (OUT / "src" / "bin" / f"{name}.rs").write_text(
                program(kind, count), encoding="utf-8"
            )
            names.append(name)
    return names


def build(name, profile):
    cargo_profile = "release" if profile == "repo" else profile
    target = OUT / "target"
    subprocess.run(
        ["cargo", "build", "--quiet", "--profile", cargo_profile, "--bin", name,
         "--manifest-path", str(OUT / "Cargo.toml"), "--target-dir", str(target)],
        check=True,
    )
    return (target / cargo_profile / f"{name}{EXE}").stat().st_size


def main():
    args = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    args.add_argument("--pages", type=int, default=5, help="pages in the larger app")
    args.add_argument("--kinds", nargs="+", default=KINDS, choices=KINDS)
    args.add_argument("--profiles", nargs="+", default=["stock", "repo"],
                      choices=["stock", "repo", "abort"])
    args = args.parse_args()
    if args.pages < 2:
        sys.exit("--pages must be at least 2")
    generate(args.kinds, args.pages)
    print(f"{'kind':18} {'profile':7} {'1 page':>10} {f'{args.pages} pages':>10} {'per page':>9}")
    for kind in args.kinds:
        stem = kind.replace("-", "_")
        for profile in args.profiles:
            one = build(f"{stem}_1", profile)
            many = build(f"{stem}_{args.pages}", profile)
            each = (many - one) / (args.pages - 1) / 1024
            print(f"{kind:18} {profile:7} {one:>10} {many:>10} {each:>7.1f}KB", flush=True)


if __name__ == "__main__":
    main()
