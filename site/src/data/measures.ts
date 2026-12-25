// Copied from docs/benchmarks.md, crates/sagui/docs/binary-size.md and wasm.md,
// which say how each was measured. A null is shown as "not measured yet".
export type Measure = { name: string; note: string; value: string | null };
export const sizes: Measure[] = [
  { name: 'Counter', note: 'One file, GDI, fat LTO', value: '0.98 MiB' },
  { name: 'The same, panic = "abort"', note: 'The smallest of the release settings', value: '0.69 MiB' },
  { name: 'Form', note: 'Validation, a select and a date picker', value: '2.05 MiB' },
  { name: 'Data table', note: 'Sorting, filtering and virtual rows', value: '1.86 MiB' },
  { name: 'Counter in the browser', note: 'WebAssembly after gzip, without its JavaScript', value: '372 KiB' },
];
export const speeds: Measure[] = [
  { name: 'Start to first frame', note: 'A test program without a window', value: '23 ms' },
  { name: 'Click to finished frame', note: 'One checkbox, median', value: '2.6 µs' },
  { name: 'Select in a tree', note: '100,000 leaves, median', value: '4.2 µs' },
  { name: 'Show a list', note: '100,000 rows', value: '1.6 ms' },
  { name: 'Memory of the counter', note: 'Private bytes, GDI', value: '3.4 MiB' },
  { name: 'Processor time at rest', note: 'Over ten seconds', value: '0 ms' },
];
