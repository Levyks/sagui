// Filled in at release from a quiet machine. A null is shown as "not measured
// yet", never as a number.
export type Measure = { name: string; note: string; value: string | null };
export const sizes: Measure[] = [
  { name: 'Counter, GDI', note: 'Windows, release, stripped', value: null },
  { name: 'Counter, Direct2D', note: 'Windows, release, stripped', value: null },
  { name: 'Counter, software', note: 'Windows, release, stripped', value: null },
  { name: 'Counter, WebAssembly', note: 'After Brotli', value: null },
  { name: 'Orders example', note: 'Tables, forms, dialogs and navigation', value: null },
];
export const speeds: Measure[] = [
  { name: 'Start to first frame', note: 'Counter, warm file cache', value: null },
  { name: 'Click to finished frame', note: 'One checkbox in a full window', value: null },
  { name: 'Scroll a table', note: '100,000 rows, one frame', value: null },
  { name: 'Move a selection', note: '100,000 rows', value: null },
  { name: 'Memory at rest', note: 'Counter, private working set', value: null },
  { name: 'Frames drawn while idle', note: 'One minute with no input', value: null },
];
