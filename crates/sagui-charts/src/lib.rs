//! Charts for sagui: [`line_chart`] with axes and a tooltip, and [`sparkline`].
//!
//! Values are `f64`. A value that is not finite, such as `f64::NAN`, is a gap.
//! Times are seconds since the Unix epoch and must ascend.
//!
//! ```
//! use sagui::prelude::*;
//! use sagui_charts::line_chart;
//!
//! let times = signal(vec![0.0, 60.0, 120.0]);
//! let inbound = signal(vec![3.0, f64::NAN, 5.0]);
//! let view = line_chart(times)
//!     .series("Inbound", inbound)
//!     .area()
//!     .height(200);
//! ```

mod chart;
mod glide;
mod legend;
mod palette;
mod scale;
mod sparkline;
mod strings;

pub use chart::{LineChart, line_chart};
pub use palette::series_color;
pub use sparkline::{Sparkline, sparkline};
