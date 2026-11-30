//! Theme system for the terminal UI.
//!
//! Provides customizable color schemes and styling options.
//!
//! # Approved Colors (Cyber Theme)
//!
//! | Color       | Hex Code | Constant   | Usage                              |
//! |-------------|----------|------------|------------------------------------|
//! | Cyan/Green  | #01f4cb  | `CYAN`     | The accent: status, the selected tab |
//! | Purple      | #cb01f4  | `PURPLE`   | Syntax keywords only               |
//! | Red         | #e06c75  | `RED`      | Failures                           |
//! | White       | #ffffff  | `WHITE`    | The user's words, text on a fill   |
//! | Light gray  | #f2f2f2  | `LIGHT_GRAY` | Content text                     |
//! | Gray        | #808080  | `GRAY`     | Meta text                          |
//! | Dim gray    | #5a5a5a  | `DIM_GRAY` | Chrome: borders, rules, guides     |
//! | Graphite    | #191919  | `BLACK`    | Background                         |

mod cyber;
mod theme;

pub use cyber::{cyber_theme, BLACK, CYAN, DIM_GRAY, GRAY, LIGHT_GRAY, PURPLE, RED, WHITE};
pub use theme::{BorderStyle, Theme, ThemeColors};
