// One entry per page under /components. `examples` are demos: a file in
// demos/src/demos and a line in demos/sizes.txt.
export type Control = {
  slug: string; name: string; note: string; guide?: string; text?: string;
  examples: { id: string; title?: string; text?: string }[];
  keys?: [string, string][];
};
type More = Partial<Omit<Control, 'slug' | 'name' | 'note'>>;
const c = (slug: string, name: string, note: string, demo: string, more: More = {}): Control =>
  ({ slug, name, note, examples: [{ id: demo }], ...more });
const group = (title: string, items: Control[]) => ({ title, items });

export const controls = [
  group('Actions', [
    c('button', 'Button', 'Starts something. One primary button per surface.', 'button', { keys: [['Enter, Space', 'Runs the action']] }),
    c('menu-button', 'Split and menu buttons', 'A main action with others behind it, or a list of actions alone.', 'menu_buttons', { guide: 'controls', keys: [['Down', 'Opens the menu'], ['Esc', 'Closes it']] }),
    c('toggle-button', 'Toggle button', 'A button that stays pressed while something is on.', 'toggle_buttons', { keys: [['Enter, Space', 'Switches it']] }),
    c('toolbar', 'Toolbar', 'Frequent actions in one row, which leave the focus where it was when clicked.', 'toolbar', { guide: 'controls', keys: [['Left, Right', 'Moves between the buttons']] }),
    c('menu', 'Menus', 'A menu bar, submenus, and a context menu on right-click.', 'menus', { guide: 'controls', keys: [['Up, Down', 'Moves in the menu'], ['Right, Left', 'Opens and closes a submenu'], ['Enter', 'Chooses'], ['Esc', 'Closes the topmost menu']] }),
    c('command-palette', 'Command palette', 'Every action of the application, found by typing.', 'palette', { guide: 'popups', keys: [['Ctrl+K', 'Opens it here. No key is taken unless you set one.'], ['Up, Down', 'Moves in the results'], ['Enter', 'Runs the action']] }),
  ]),
  group('Input', [
    c('text-input', 'Text input', 'One line of text, with a label, a hint and rules.', 'text_input', { guide: 'forms' }),
    c('password', 'Password', 'Hidden text, with a button to look at it.', 'password', { guide: 'forms' }),
    c('multiline', 'Multi-line text', 'Notes, messages and code. Grows with its text up to a limit.', 'multiline', { guide: 'forms', keys: [['Ctrl+Z, Ctrl+Y', 'Undo and redo']] }),
    c('number', 'Number input', 'Bound to the number type you already have.', 'number', { guide: 'forms', keys: [['Up, Down', 'One step more or less']] }),
    c('select', 'Select', 'One value or several, from a list that can be searched.', 'select_box', { guide: 'data-controls', keys: [['Down', 'Opens the list'], ['Enter', 'Chooses'], ['Esc', 'Closes without a change']] }),
    c('choices', 'Checkbox, radio and switch', 'Yes or no, one of a few, and settings that apply at once.', 'choices', { keys: [['Space', 'Switches a checkbox or a switch'], ['Up, Down', 'Moves the choice in a radio group']] }),
    c('segmented', 'Segmented control', 'One of a few views, all in sight.', 'segments', { guide: 'navigation-and-feedback', keys: [['Left, Right', 'Moves the choice'], ['Home, End', 'First and last']] }),
    c('slider', 'Slider', 'A value or a range where feeling matters more than typing.', 'sliders', { keys: [['Left, Right', 'One step'], ['Home, End', 'The least and the most']] }),
    c('date', 'Date and time', 'Typed or picked, in the order the language expects.', 'dates', { guide: 'forms' }),
    c('calendar', 'Calendar', 'The month itself, when choosing a day is the task.', 'calendars', { keys: [['Arrow keys', 'Moves by a day or a week'], ['Enter', 'Chooses the day']] }),
    c('color', 'Color picker', 'A swatch, a hex value and a picker behind them.', 'colors', { guide: 'controls' }),
    c('form', 'Form', 'Fields that validate together and are sent together.', 'forms', { guide: 'forms', keys: [['Enter', 'Submits from any single-line field']] }),
  ]),
  group('Data', [
    c('list', 'List', 'Rows of anything, selected by key. These can be dragged into another order.', 'lists', { guide: 'data-controls', keys: [['Up, Down', 'Moves the selection'], ['Alt+Up, Alt+Down', 'Moves the row']] }),
    c('table', 'Table', 'Typed columns that sort, resize, hide and copy.', 'tables', { guide: 'data-controls', keys: [['Up, Down', 'Moves by a row'], ['Shift+Up, Shift+Down', 'Extends the selection'], ['Ctrl+C', 'Copies the selected rows']] }),
    c('tree', 'Tree', 'Nested data with checks that follow their children.', 'trees', { guide: 'tree', keys: [['Right, Left', 'Opens and closes a branch'], ['Space', 'Checks the row']] }),
    c('virtual', 'Virtual list and grid', 'As many items as you have. Only those in view are built.', 'virtual_items', { guide: 'data-controls' }),
    c('badge', 'Badge', 'A status or a count, in a word.', 'badges', { guide: 'navigation-and-feedback' }),
    c('text', 'Formatted text', 'Bold, italic, links and emoji in one paragraph.', 'rich_text', { keys: [['Tab', 'Goes to the next link'], ['Enter', 'Follows it']] }),
    c('chart', 'Charts', 'Lines over time with axes, and small ones without.', 'charts', { guide: 'more-crates', text: 'A crate of its own: <code>cargo add sagui-charts</code>.', keys: [['Left, Right', 'Moves along the times'], ['Page Up, Page Down', 'Jumps'], ['Home, End', 'The first and the last time'], ['Esc', 'Hides the values']] }),
    c('hex', 'Hex view', 'Bytes as hex and text, any number of them.', 'hex', { guide: 'more-crates', text: 'A crate of its own: <code>cargo add sagui-extras</code>.', keys: [['Arrow keys', 'Moves by a byte or a row'], ['Ctrl+C', 'Copies as the column in use shows it'], ['Ctrl+Shift+C', 'Copies as the other column']] }),
    c('metric-card', 'Metric card', 'One number that matters, and what is behind it.', 'metrics', { guide: 'controls', text: 'The small chart is from <code>sagui-charts</code>.' }),
    c('code', 'Code box', 'Highlighted code, to read or to edit.', 'code', { guide: 'forms' }),
  ]),
  group('Feedback', [
    c('toast', 'Toast', 'Says what just happened, and lets it be undone.', 'toast', { guide: 'navigation-and-feedback' }),
    c('info-bar', 'Info bar', 'A message that stays until it no longer matters.', 'info_bars', { guide: 'navigation-and-feedback' }),
    c('status-dot', 'Status dot', 'A state in one colour, with its name for those who cannot see it.', 'status_dots', { guide: 'navigation-and-feedback' }),
    c('tooltip', 'Tooltip', 'A name or a detail on hover and on keyboard focus.', 'tooltips', { guide: 'popups', keys: [['Esc', 'Hides it']] }),
    c('progress', 'Progress', 'How far along, or only that work goes on.', 'progress'),
    c('skeleton', 'Skeleton', 'The shape of what is loading, so nothing jumps.', 'loading'),
    c('empty-state', 'Empty state', 'Nothing here yet, and what to do about it.', 'empty', { guide: 'navigation-and-feedback' }),
    c('dialog', 'Dialog', 'One question that has to be answered first.', 'dialogs', { guide: 'popups', keys: [['Enter', 'The default action'], ['Esc', 'Cancels']] }),
    c('popup', 'Popup', 'Any view, beside the control that opened it.', 'popups', { guide: 'popups', keys: [['Tab', 'Goes into the popup'], ['Esc', 'Closes it']] }),
  ]),
  group('Navigation', [
    c('tabs', 'Tabs', 'Pages that share a place. They can close, scroll, reorder and move.', 'tabs', {
      guide: 'navigation-and-feedback',
      examples: [{ id: 'tabs' }, { id: 'tabs_linked', title: 'From one strip to another', text: 'Drag a tab to the other side, or press <code>Ctrl+Alt+PageDown</code>.' }], keys: [['Left, Right', 'Moves between tabs']] }),
    c('navigation-view', 'Navigation view', 'The sections of an application, in a pane that folds.', 'navigation', { guide: 'navigation-and-feedback' }),
    c('routes', 'Routes', 'Pages with a history, behind a navigation view that follows it.', 'routes', { guide: 'navigation' }),
    c('master-detail', 'List and details', 'Side by side where there is room, one after the other where there is not.', 'list_details', { guide: 'navigation-and-feedback', keys: [['Alt+Left', 'Back to the list on a narrow window']] }),
    c('breadcrumbs', 'Breadcrumbs', 'Where this is, and the way back up.', 'crumbs'),
    c('expander', 'Expander', 'Details for those who ask for them.', 'expanders', { guide: 'controls', keys: [['Enter, Space', 'Opens and closes it']] }),
  ]),
  group('Phones', [
    c('pages', 'Page stack', 'Pages over each other. Back closes the one on top.', 'phone_pages', { guide: 'phone', keys: [['Alt+Left', 'Goes back']] }),
    c('bottom-bar', 'Bottom bar', 'A navigation view whose destinations move to the bottom on a narrow window.', 'phone_bar', { guide: 'phone', keys: [['Left, Right', 'Moves between destinations']] }),
    c('bottom-sheet', 'Bottom sheet', 'A few choices from the bottom edge. Pull it down to close it.', 'phone_sheet', { guide: 'phone', keys: [['Esc', 'Closes it']] }),
    c('swipe-actions', 'Swipe actions', 'Actions behind a row. With a mouse they are in its context menu.', 'phone_swipe', { guide: 'phone' }),
    c('pull-to-refresh', 'Pull to refresh', 'Loads again when a list is pulled past its start.', 'phone_refresh', { guide: 'phone', keys: [['F5', 'Refreshes']] }),
    c('zoomable', 'Zoomable', 'Two fingers or Ctrl and the wheel enlarge it, one finger or a drag moves it.', 'phone_zoom', { guide: 'phone', keys: [['+, -', 'Larger and smaller'], ['0', 'The whole again']] }),
  ]),
  group('Layout', [
    c('stack', 'Rows and columns', '<code>row!</code> and <code>col!</code>, with a gap and children that grow.', 'stacks', { guide: 'layout-contract',
      examples: [{ id: 'stacks' }, { id: 'aligned', title: 'A row of fields', text: '<code>.align_controls()</code> lines up the boxes, whatever stands above or below them.' }] }),
    c('grid', 'Grid', 'Tracks that are fixed, fitted or shared, and cells that span them.', 'grids', { guide: 'layout-contract' }),
    c('dock', 'Dock panel', 'Children at the edges, and the last one in what is left.', 'docks', { guide: 'controls' }),
    c('wrap', 'Wrap panel', 'Fills a line, then starts another.', 'wrapping', { guide: 'layout-contract' }),
    c('splitter', 'Splitter', 'Two panes and a bar between them to drag.', 'splitters', { keys: [['Left, Right', 'Moves the bar']] }),
    c('responsive', 'Breakpoints', 'Another layout when there is less room.', 'adaptive', { guide: 'layout-contract' }),
  ]),
  group('Drawing and more', [
    c('custom-paint', 'Custom drawing', 'Paths, text and shapes, repainted when a signal they read changes.', 'drawing', { guide: 'controls' }),
    c('shapes', 'Shapes and separators', 'Rectangles, ellipses, lines and paths, ready to place.', 'shapes', { guide: 'controls' }),
    c('picture', 'Image', 'Pixels, fitted, cropped or stretched into their place.', 'pictures', { guide: 'controls' }),
    c('web-page', 'Web page', 'A page of the system\'s web engine inside a layout.', 'web_page', { guide: 'more-crates', text: 'A crate of its own: <code>cargo add sagui-webview</code>. Here it is an <code>iframe</code>.' }),
    c('translations', 'Languages', 'Your texts, dates and numbers, switched while the application runs.', 'languages', { guide: 'translations', text: 'A crate of its own: <code>cargo add sagui-i18n</code>. The texts are in one TOML file for each language.' }),
    c('style', 'A look of your own', 'Sizes for every control, colours for one.', 'custom_look', { guide: 'theming',
      examples: [{ id: 'tokens', title: 'Sizes are tokens', text: 'Move the sliders. The controls follow, and the code below them is what you would write. <code>theme_scope_with</code> starts from the theme around it, so light and dark still work.' },
        { id: 'custom_look', title: 'One control on its own', text: '<code>.style()</code> gets the finished look of a control and returns another.' }] }),
    c('icon', 'Icons', 'An optional set of outlines that follow the theme.', 'icon_set', { guide: 'icons' }),
    c('file-drop', 'File drop', 'Files from the desktop, dropped on a part of the window.', 'file_drop', { guide: 'drag-and-drop', text: 'The button is for those who do not drag, and for phones.' }),
    c('drag-and-drop', 'Drag and drop', 'Typed values between views. With a finger, hold a card first. Each drag has a button that does the same.', 'board', { guide: 'drag-and-drop', keys: [['Esc', 'Cancels a drag']] }),
  ]),
];
export const flat = () => controls.flatMap((g) => g.items);
/** A note without its markup, for titles and search. */
export const plain = (note: string) => note.replace(/<[^>]+>/g, '');
