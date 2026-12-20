//! Scratchpad paper geometry and motion, ported from Electron
//! `components/app/scratchpad/scratchpadPaper.ts`: panel paper frames, the
//! slim-strip conveyor ordering, and the per-strip motion decision (direct
//! move vs. wrap-around out of the viewport). Pure — framer-specific value
//! encoding is represented as plain keyframe vectors for the host to feed to
//! its animation driver.

use std::collections::HashMap;

/// 挪动、长高的曲线（与抽屉滑出同一条）。
pub const PAPER_EASE: [f64; 4] = [0.22, 1.0, 0.36, 1.0];

/// 绕一圈去底部：一共多久，离开视口用掉的那一段占多少。
pub const WRAP_DURATION: f64 = 0.58;
pub const WRAP_LEAVE: f64 = 0.5;
pub const WRAP_RISE_EASE: [f64; 4] = [0.2, 0.8, 0.3, 1.0];

/// 展开整页里细纸带多高；面板里矮一些，展开时长到这么高。
pub const SLIM_HEIGHT: f64 = 36.0;
pub const PANEL_SLIM_HEIGHT: f64 = 28.0;

/// 左缘面板：宽 min(368px, 窗口宽 − 24px)。
pub fn panel_width_for(view_width: f64) -> f64 {
    368.0_f64.min(view_width - 24.0)
}

/// 面板顶上那条信息条：离窗口顶 40px（让开标题栏），64px 高。
pub const PANEL_BAND_TOP: f64 = 40.0;
pub const PANEL_BAND_HEIGHT: f64 = 64.0;
pub const PANEL_PROTRUDE: f64 = 36.0;
/// 面板底部三格细纸带的上沿离窗口底边多远（隔 6px，最下面一格离底边 16px）。
pub const PANEL_SLIM_FROM_BOTTOM: [f64; 3] = [112.0, 78.0, 44.0];
/// 面板下面那一页给细纸带让出来的高度。
pub const PANEL_SLIM_ROOM: f64 = PANEL_SLIM_FROM_BOTTOM[0];
/// 细纸带上的字从左边多远起：展开整页 186px 对面板 26px，差的 160px 写在
/// --scratchpad-slim-shift 上。
pub const PANEL_SLIM_SHIFT: f64 = 160.0;

/// 一条纸的框（px）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperFrame {
    pub top: f64,
    pub left: f64,
    pub width: f64,
    pub height: f64,
}

/// 面板里一条纸的框（窗口坐标）：slot 是 'band' 或细纸带的第几格（0 最上）。
pub fn panel_paper_frame(slot: PaperSlot, view_width: f64, view_height: f64) -> PaperFrame {
    let width = panel_width_for(view_width) + PANEL_PROTRUDE;
    match slot {
        PaperSlot::Band => PaperFrame { top: PANEL_BAND_TOP, left: 0.0, width, height: PANEL_BAND_HEIGHT },
        PaperSlot::Slim(index) => {
            let clamped = index.min(PANEL_SLIM_FROM_BOTTOM.len() - 1);
            PaperFrame {
                top: view_height - PANEL_SLIM_FROM_BOTTOM[clamped],
                left: 0.0,
                width,
                height: PANEL_SLIM_HEIGHT,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperSlot {
    Band,
    Slim(usize),
}

/// 细纸带的上下次序传送带：`useSlimOrder` 的纯核。新收下来的落在最下面一格，
/// 原来在下面的往上挪让位，已经在上面的不动。`slim` 是这次该在细纸带上的页
/// （按 tabs 的先后）。返回新次序；宿主只在它变了时存起来。
pub fn slim_order_step<T: PartialEq + Clone>(previous: &[T], slim: &[T]) -> Vec<T> {
    let kept: Vec<T> = previous.iter().filter(|id| slim.contains(id)).cloned().collect();
    let mut next = kept.clone();
    for id in slim {
        if !kept.contains(id) {
            next.push(id.clone());
        }
    }
    next
}

/// 一条纸这一次怎么动的关键参数。
#[derive(Debug, Clone, Copy)]
pub struct PaperMotionOptions {
    pub calm: bool,
    /// 绕一圈时离开视口要到哪（纸的上沿，再减去纸自己的高）、从哪回来。
    pub above: f64,
    pub below: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PaperMotionKind {
    /// 直接挪到新的框：animate 就是 frame；curve 是 PAPER_EASE 0.52s（calm 时 0s）。
    Direct,
    /// 绕一圈：先往上出去、视口外跳到下面、再升上来。关键帧见 `wrap_keyframes`。
    Wrap,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaperMotion {
    pub key: String,
    pub kind: PaperMotionKind,
    pub frame: PaperFrame,
    pub transition_duration: f64,
    /// faceIn / faceOut 的 duration 与 delay。
    pub face_in: (f64, f64),
    pub face_out: (f64, f64),
}

impl PaperMotion {
    /// 绕一圈的关键帧时间（transition.times）与各段曲线。
    pub fn wrap_times() -> [f64; 4] {
        [0.0, WRAP_LEAVE, WRAP_LEAVE + 0.0005, 1.0]
    }

    /// 绕一圈四段的 top 关键帧（null 起步表示从此刻位置起，由宿主动画库表达）。
    pub fn wrap_top_keyframes(&self, previous_frame: PaperFrame, above: f64, below: f64) -> [f64; 3] {
        debug_assert_eq!(self.kind, PaperMotionKind::Wrap);
        let _ = previous_frame;
        [above - previous_frame.height, below, self.frame.top]
    }
}

/// `usePaperMotions` 的纯核：每一条纸这一次怎么动。框或样子没变时复用上一次
/// 的动法——upstream 复用同一个对象，因为换一个 animate 对象动画就会从半路
/// 改道去终点，绕一圈的那一下会被截断。
pub struct PaperMotionMemo {
    previous: HashMap<String, (String, String, PaperFrame, PaperMotion)>,
}

impl Default for PaperMotionMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl PaperMotionMemo {
    pub fn new() -> Self {
        Self { previous: HashMap::new() }
    }

    /// 一条纸这一次的动法。`slim_mode` 是细纸带的 mode 名；`mode` 是这一页现在
    /// 的身份。memo 里没有这一条时不是绕一圈（直接挪）。
    pub fn motion(
        &mut self,
        id: &str,
        mode: &str,
        slim_mode: &str,
        frame: PaperFrame,
        options: PaperMotionOptions,
    ) -> PaperMotion {
        let key = format!(
            "{}|{}|{}|{}|{}|{}",
            mode, frame.top, frame.left, frame.width, frame.height,
            if options.calm { 1 } else { 0 }
        );
        if let Some((prev_key, _, _, prev_motion)) = self.previous.get(id) {
            if *prev_key == key {
                return prev_motion.clone();
            }
        }
        let previous = self.previous.get(id).cloned();
        let to_bottom = !options.calm
            && previous.is_some()
            && previous.as_ref().map(|(_, prev_mode, _, _)| prev_mode.as_str()) != Some(slim_mode)
            && mode == slim_mode;
        let motion = if to_bottom {
            PaperMotion {
                key: key.clone(),
                kind: PaperMotionKind::Wrap,
                frame,
                transition_duration: WRAP_DURATION,
                face_in: (0.01, WRAP_DURATION * WRAP_LEAVE),
                face_out: (0.01, WRAP_DURATION * WRAP_LEAVE),
            }
        } else {
            PaperMotion {
                key: key.clone(),
                kind: PaperMotionKind::Direct,
                frame,
                transition_duration: if options.calm { 0.0 } else { 0.52 },
                face_in: (if options.calm { 0.12 } else { 0.22 }, if options.calm { 0.0 } else { 0.14 }),
                face_out: (if options.calm { 0.08 } else { 0.14 }, 0.0),
            }
        };
        self.previous.insert(id.to_owned(), (key, mode.to_owned(), frame, motion.clone()));
        motion
    }

    /// 上一次的框（绕一圈的关键帧需要），没有则 None。
    pub fn previous_frame(&self, id: &str) -> Option<PaperFrame> {
        self.previous.get(id).map(|(_, _, frame, _)| *frame)
    }

    /// 上一次的 key 与这次相同（宿主据此跳过动画对象重建）。
    pub fn is_reused(&self, id: &str, key: &str) -> bool {
        self.previous.get(id).is_some_and(|(prev_key, _, _, _)| prev_key == key)
    }
}
