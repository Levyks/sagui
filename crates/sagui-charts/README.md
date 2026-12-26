# `sagui-charts`

Line charts with axes, a legend and a tooltip, and small lines without axes, for [sagui](https://github.com/Levyks/sagui).

```rust,ignore
use sagui::prelude::*;
use sagui_charts::{line_chart, sparkline};

let times = signal(vec![0.0, 60.0, 120.0]);
let inbound = signal(vec![3.0, 4.5, 5.0]);
col![
    line_chart(times).series("Inbound", inbound).area().legend().height(200),
    sparkline(inbound).height(32),
]
```

A value that is not finite, such as `f64::NAN`, is a gap. Its version always matches that of `sagui`.

Documentation: [docs.rs/sagui-charts](https://docs.rs/sagui-charts). Licence: MIT.
