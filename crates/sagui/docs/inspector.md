# Inspector

`sagui-inspect` looks into a running sagui application and uses it, like the developer tools of a browser. People use its window. AI agents and scripts use its commands, or its MCP server. All three talk to the same application at the same time and share the selected widget.

## Set it up

Install the program once, in the version of the `sagui` that your application uses:

```sh
cargo install sagui-inspector
```

Then run your application with the feature `inspect` in a debug build:

```sh
cargo run --features sagui/inspect
```

`sagui/inspect` works without a change in your `Cargo.toml`. A release build contains nothing of the inspector, even with the feature on. The feature also turns on `a11y`, which a release build keeps. It is on by default, but a small web build may leave it out.

## The window

Press **Ctrl+Shift+I** in the application, or run `sagui-inspect`. An application that uses these keys itself keeps them.

- **Pick**: then click a widget in the application. The click selects it and does not reach the application. Escape cancels.
- **Widgets**: the tree of widgets as lines of code, each with its size, id, state and source line. Search looks at kinds, names, ids and files, such as `form.rs:97`. "All" also shows what widgets are made of. The line below the tree leads from the window to the selected widget.
- **Details** of the selected widget: the line of your code that made it, its state, its size and where that size comes from, and its problems. A click on the line opens your editor there: the one in `SAGUI_EDITOR`, or Visual Studio Code. The copy button copies a description to paste into a chat.
- **Problems**: what a user would trip over at the present size of the window.
- **Performance**: time and number of frames.

The window connects again by itself after you build and start the application anew.

## The commands

```sh
sagui-inspect run -- cargo run --features sagui/inspect
sagui-inspect tree
sagui-inspect fill Name "Ada"
sagui-inspect click Save
sagui-inspect problems
sagui-inspect shot page.png
```

`run` starts the application in the background, so that it does not take the keyboard from you, and returns once its window can be inspected. Every command that uses the application says what changed on screen. What a dialog covers is not gone, and the answer says so.

A widget is given as its name (`Save`), its kind and name (`"button Save"`), an id from the tree (`#12`, or `#2:12` in a second window), or one inside another (`"dialog Delete > button Delete"`). If several match, the command lists them, each with what is around it and its source line, and does nothing.

A minimized window can be read and used. `resize` and `sheet` open it first, since it keeps its size otherwise, and do not take the keyboard from you on Windows.

`sagui-inspect --help` has all commands. `--json` prints JSON, and a command that fails ends with a code other than 0.

## Pages in a browser

Build your page with the feature `inspect` and without `--release`, serve it as you always do, and open it with

```sh
sagui-inspect web http://localhost:8080
```

From then on the page is an application like any other: in the window, for the commands and for MCP. It has a small odd number in place of a process id, and Pick, pictures, clicks and source lines work the same. Nothing has to be installed or turned on in the browser.

`--no-open` prints the address instead, for a browser of your choice on this computer. It works once, within ten minutes, and for this site only: if `localhost:8080` leads on to another address, give that one. The page takes the part behind `#sagui-inspect=` out of its address and remembers its connection for the tab, so you can load the page again after a build. After the inspector's bridge has ended, open the page with the command again.

Differences from a desktop application:

- Ctrl+Shift+I stays with the browser. Run `sagui-inspect` for the window.
- A hidden tab answers, but browsers slow it down and do not draw it.
- Bringing a tab to the front is up to you.

## Android

Build the application for Android with the feature `inspect` in a debug build, install it, and run

```sh
sagui-inspect android com.example.myapp
```

This starts the application if needed and connects it. Then it is an application like any other, with the name of its package: `sagui-inspect tree --app com.example.myapp`. In the window, press Pick and touch a widget on the device. Pictures are drawn by Android itself.

- With several devices connected, the command asks for one with `--device`, as listed by `adb devices`. It never chooses by itself.
- After a new build the inspector finds the application again on the same device.
- Everything goes through adb, by cable or by its wireless debugging. The application needs no permission for it, also not for the internet, but it must be debuggable, as debug builds are.
- The window has the size of the screen, so `resize` does nothing and `sheet` shows one size.
- Android stops applications that nobody sees. Bring yours to the front if it does not answer.

## AI agents

Give an agent the [MCP server](ai-agents.md#the-inspector-as-an-mcp-server) if it can take one. One that only runs commands needs nothing else. Put this into the instructions of your project:

```text
After a change of the user interface:
1. sagui-inspect run -- cargo run --features sagui/inspect
2. sagui-inspect tree, then use what you changed with click, fill and press
3. sagui-inspect problems, also after `sagui-inspect resize 480x600`
4. sagui-inspect sheet sheet.png, and look at it once
"This widget" is the one that `sagui-inspect selected` prints.
```

[AI agents](ai-agents.md) has more to put there, about sagui itself. For an agent that speaks the Model Context Protocol, add `sagui-inspect mcp` as a server on standard input and output. It has five tools: `look`, `act`, `problems`, `picture` and `window`.

`sagui-inspect mcp --read-only` leaves out `act`, every change of size or theme, and pictures that need them. The application itself refuses all else on such a connection. Use it wherever looking is enough, such as for reviews. Looking still reads everything on the window, takes some of the time of the application, and has it work out its layout anew for each picture.

Text that an application shows can come from anywhere, such as a message from a stranger. Each result of the server marks it as data, and the inspector cuts what is too long and removes signs that a terminal would obey. An agent can still be fooled by what it reads, so give it no more than it needs.

## What counts as a problem

| Kind | Meaning |
| :--- | :--- |
| `cut_off` | text that is not shown whole and has no ellipsis |
| `outside` | text that sticks out of its widget, or lies above or below it |
| `overflow` | children that need more room than their container has |
| `unreachable` | a control outside of the window that no scrolling brings back |
| `covered` | a control under something else |
| `small` | a control smaller than 16 pixels |
| `empty` | a control without a size |
| `unnamed` | a control without a name for screen readers and tests |
| `contrast` | text with a contrast below 3 against what is drawn behind it |
| `same_key` | two rows of a list, table, select or tree with the same key; found in debug builds |

Text and controls that are only scrolled away do not count. Disabled and busy controls are not checked for contrast.

## Safety

An application that can be inspected lets the inspector do what you can do at its window: read every text on it, click, type, press keys, take pictures, change its size and theme, and bring it to the front. By pasting, that includes what is on your clipboard. The inspector also learns names of source files, the folder the application was started in, and how long frames take. Password fields are masked in everything it reads and in pictures, also while you have one shown. A password that the application shows as ordinary text is not. It cannot read files, variables or memory.

- **Only when you ask.** Nothing listens without the feature `inspect`, and then only in builds with debug assertions. A release build has none, unless your profile turns `debug-assertions` on. `SAGUI_INSPECT=0` keeps a debug build from listening.
- **Only from this computer.** The application listens on `127.0.0.1`, at a random port.
- **Only with the token.** A connection must first send a random token, or it is closed without a word. The token is in a file in your user folder (`%LOCALAPPDATA%\sagui-inspect` on Windows, `$XDG_RUNTIME_DIR/.sagui-inspect` on Linux) that other users cannot read, and which is removed when the application closes. Connections that have not shown it have three seconds, and there can be few of them: when there are more, the oldest has to go, so nobody can keep an inspector out.
- **Pages in a browser** cannot listen, so `sagui-inspect web` starts a bridge that does, also on `127.0.0.1` only. Page and bridge each prove that they know a key, and neither sends it, so another program at that port learns nothing. The key in the address works once, for ten minutes and for one site. The bridge ends by itself after half an hour without a page, and a link that was not used by then ends with it. The link is in the command line of the browser, where other programs of yours can see it, which is why it works only once: if somebody else was faster, the page does not connect. Two commands that start at the same moment can start a bridge each. Both work. A page connects to nothing but this computer.
- **On Android** the application listens on a local socket instead of a port, and hangs up on everything that is not adb. Each inspector has adb open a port on your computer for as long as it is connected. Other programs could use that port, so the application asks for a token too. adb writes it into the private folder of the application, one for each inspector, which Android allows for debuggable applications only.
- **Nothing stays.** When an inspector goes, so do its outline, Pick and the light or dark it tried. `sagui-inspect theme` is the exception: it lasts until `theme own`.

What this does not stop: a program that runs as you can read the token, and could then use the application. It could also do so without sagui, as you can.

## Limits

- Values of signals cannot be seen, and nothing can be edited live.
- Native parts, such as system dialogs, menus of the system and web views, are not in the tree or in pictures.
- With Direct2D and wgpu, pictures are drawn by another renderer, and text can differ slightly.
