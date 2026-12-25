export const apps: { id: string; name: string; about: string; made: string; phone?: boolean }[] = [
  { id: 'field_notes', name: 'Field notes', about: 'A wildlife survey log. Filter it, sort it, confirm a sighting and undo that, or add your own.',
    made: 'A typed table over one signal, a detail panel that appears when there is room for it, a validated form in a dialog, toasts with undo, and a bar chart drawn by hand.' },
  { id: 'equalizer', name: 'Equalizer', about: 'Drag the points on the curve. The sliders and the preset follow, because they read the same signal.',
    made: 'The curve is a control of its own, written against the same trait the built-in ones use: it measures, paints and takes the pointer and the arrow keys. The rest is stock.' },
  { id: 'workspace', name: 'Workspace', about: 'An editor for a small drawing language. Change a number in the flower, or type nonsense and click the problem it lists.',
    made: 'A code box with a language of our own, undo and redo, tabs that mark unsaved files, a tree, two splitters, a command palette, and a picture that is a function of the text. The language is in a second file, with its own tests.' },
  { id: 'phone_shopping', name: 'Shopping', phone: true, about: 'A shopping list for a phone. Swipe a row, or right-click it, open a recipe and add what it needs.',
    made: 'A page stack over a navigation view with a bottom bar, a virtual list with swipe actions, a bottom sheet with a form, and toasts with undo, in finger-sized controls. The same views answer to a mouse and a keyboard.' },
];
