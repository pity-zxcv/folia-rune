//! fume (浮名): the whole lyric sheet typeset as one article, with a camera travelling through it.
//!
//! Ported so far: the pure logic layer (math helpers, word-range reveal timing, passed-line
//! text styles). Still in the original: the article layout (column placement), the camera,
//! and the canvas rendering — see `porting/fume-breakdown.md` at the workspace root.
#![allow(dead_code)]

pub mod article;
pub mod background;
pub mod camera;
pub mod draw;
pub mod math;
pub mod measure;
pub mod reveal;
pub mod text_style;
pub mod tuning;
pub mod typeset;
