// The guides are files of the repository, read on GitHub too. This is their
// order and what each is for.
export const guides = [
  { title: 'Start', items: [
    ['getting-started', 'Your first application', 'Build a counter, then test it.'],
    ['reactivity', 'Signals and lifetimes', 'What updates, when, and who owns it.'],
    ['layout-contract', 'Layout', 'How rows, columns and sizes behave.'],
    ['theming', 'Theming', 'Presets, accents, density, tokens.'],
  ] },
  { title: 'Build', items: [
    ['forms', 'Forms', 'Binding, validation and submission.'],
    ['data-controls', 'Lists, tables and selects', 'Typed, keyed, virtual and remote data.'],
    ['tree', 'Trees', 'Checks, filters and lazy branches.'],
    ['popups', 'Popups and dialogs', 'Menus, pickers, dialogs, command palette.'],
    ['navigation-and-feedback', 'Navigation and feedback', 'Panes, tabs, toasts, badges and empty places.'],
    ['navigation', 'Routes', 'Pages with a history, links and addresses.'],
    ['async-work', 'Async', 'Loading, actions and streams, with or without a runtime.'],
    ['controls', 'Menus, colour and pictures', 'Context menus, tool bars, pickers, custom paint.'],
    ['more-crates', 'Charts, bytes and web pages', 'Widgets that are crates of their own.'],
    ['custom-widgets', 'Writing a widget', 'Measure, paint, events, focus and accessibility.'],
    ['drag-and-drop', 'Drag and drop', 'Between views, and files from outside.'],
    ['phone', 'Views for phones', 'Pages, sheets, a bottom bar, gestures.'],
    ['desktop', 'Desktop applications', 'The window where it was, and one copy at a time.'],
    ['app-icon', 'The application\'s icon', 'In the title bar, the taskbar and Explorer.'],
    ['system', 'System services', 'Notifications, sharing, files and folders.'],
    ['icons', 'Icons', 'The optional set, and your own.'],
    ['localization', 'Localization', 'Languages, dates and numbers.'],
    ['translations', 'Translations', 'Your own texts in every language, checked by the compiler.'],
  ] },
  { title: 'Inspect and AI', items: [
    ['inspector', 'Inspector', 'Look into a running application.'],
    ['ai-agents', 'Working with AI agents', 'What an agent should know about sagui.'],
    ['headless-testing', 'Testing without a window', 'Drive the real interface from cargo test.'],
  ] },
  { title: 'Ship', items: [
    ['accessibility', 'Accessibility', 'Roles, names and what each platform gets.'],
    ['rendering', 'Rendering', 'Backends and what they promise.'],
    ['android', 'On Android', 'From a template to an installed app.'],
    ['wasm', 'In the browser', 'The same application as WebAssembly.'],
    ['binary-size', 'Program size', 'What each part costs, and how to ship less.'],
    ['migrating-to-0.5', 'From 0.4 to 0.5', 'What changed and how to move.'],
  ] },
].map((g) => ({ title: g.title, items: g.items.map(([file, title, note]) => ({ file, slug: file.replaceAll('.', '-'), title, note })) }));
