//! Port of `bravaisSeamFocus.ts` — the seam's keyboard-focus kernels — adapted
//! to the port's control model. Upstream interrogates the DOM (visible,
//! non-inert, non-disabled buttons/inputs/tabs in document order); rune has no
//! DOM-style focus tracking, so the seam surface declares its controls each
//! frame as an ordered list of `SeamControl`s and these kernels answer the
//! same three questions upstream's DOM helpers answered:
//!
//! - `resolve_seam_entry` — where Tab into the seam lands: the remembered
//!   control (found by identity when the seam re-mounts in a new shape) → the
//!   selected tab → the first arrow-sequence control → any focusable control
//!   (e.g. only the filter input remains in search shape).
//! - `resolve_seam_step` — the next arrow-walk station: up/left step back,
//!   down/right step forward, no wraparound; a current control outside the
//!   sequence falls to the first.
//! - the text-entry exception — text inputs and selects never join the arrow
//!   sequence (arrows are theirs: cursor and options; the filter input's ↓ is
//!   handed to the wall), but they ARE focusable Tab entries, and Tab reaches
//!   the two-station toggle even from inside them.
//!
//! `SeamControlId` is upstream's `seamControlSelector`: the identity a control
//! keeps across seam shape changes (fold ↔ strip, flip remounts), so the
//! restoration memory can find "the one I was on" after the nodes are rebuilt.

/// A control's stable identity — upstream's dataset lookup order: tab key,
/// then section key, then seam action name, then the filter input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeamControlId {
    /// `data-bravais-tab` — a home/section tab.
    Tab(String),
    /// `data-bravais-section` — a second-level section of the home groups.
    Section(String),
    /// `data-bravais-seam-action` — a seam menu action or chrome button.
    Action(String),
    /// `data-bravais-filter-input` — the filter input.
    FilterInput,
    /// A control with no stable identity — upstream falls back to node
    /// identity, which the port cannot carry across frames; positional only.
    Anonymous,
}

/// One focusable control in the seam, in render order (upstream's DOM order).
#[derive(Clone, Debug)]
pub struct SeamControl {
    pub id: SeamControlId,
    /// `canTakeSeamFocus`: visible, not folded away, not disabled. Controls the
    /// surface renders but that cannot currently take focus are declared with
    /// `false` — upstream would exclude them from every list.
    pub focusable: bool,
    /// `isTextLike`: input/textarea/select/contenteditable — excluded from the
    /// arrow sequence, arrows inside belong to the control itself.
    pub text_like: bool,
    /// `role="tab" aria-selected="true"` — the seam's "where you are" cell,
    /// second entry candidate after the remembered control.
    pub selected_tab: bool,
}

impl SeamControl {
    pub fn action(name: &str) -> Self {
        SeamControl { id: SeamControlId::Action(name.to_string()), focusable: true, text_like: false, selected_tab: false }
    }

    pub fn tab(key: &str, selected: bool) -> Self {
        SeamControl { id: SeamControlId::Tab(key.to_string()), focusable: true, text_like: false, selected_tab: selected }
    }

    pub fn filter_input() -> Self {
        SeamControl { id: SeamControlId::FilterInput, focusable: true, text_like: true, selected_tab: false }
    }
}

/// Upstream `listSeamControls`: focusable controls in order; `controls_only`
/// drops text-like controls — the arrow-walk sequence.
pub fn list_seam_controls(controls: &[SeamControl], controls_only: bool) -> Vec<usize> {
    controls
        .iter()
        .enumerate()
        .filter(|(_, control)| control.focusable && !(controls_only && control.text_like))
        .map(|(index, _)| index)
        .collect()
}

/// Upstream `findRemembered`: the remembered control still present (by
/// identity) and able to take focus. Anonymous identities never match — like
/// upstream's selector-less controls they can only be recognised as the same
/// node, which does not survive the port's re-render.
pub fn find_remembered<'a>(controls: &'a [SeamControl], remembered: Option<&SeamControlId>) -> Option<usize> {
    let remembered = remembered?;
    if matches!(remembered, SeamControlId::Anonymous) {
        return None;
    }
    controls.iter().position(|control| control.focusable && &control.id == remembered)
}

/// Upstream `resolveSeamEntry`: remembered → selected tab → first
/// arrow-sequence control → first focusable of any kind. `None` when the seam
/// is closed or folded (nothing focusable declared).
pub fn resolve_seam_entry(controls: &[SeamControl], remembered: Option<&SeamControlId>) -> Option<usize> {
    if let Some(index) = find_remembered(controls, remembered) {
        return Some(index);
    }
    if let Some(index) = controls.iter().position(|control| control.focusable && control.selected_tab) {
        return Some(index);
    }
    list_seam_controls(controls, true).first().copied().or_else(|| list_seam_controls(controls, false).first().copied())
}

/// Upstream `resolveSeamStep`: the arrow-walk station — up/left backward,
/// down/right forward, no wraparound; a current control outside the sequence
/// (focus on seam blank space) falls to the first. `None` when there is no
/// next station.
pub fn resolve_seam_step(controls: &[SeamControl], current: Option<usize>, backward: bool) -> Option<usize> {
    let sequence = list_seam_controls(controls, true);
    if sequence.is_empty() {
        return None;
    }
    let position = current.and_then(|index| sequence.iter().position(|entry| *entry == index));
    match position {
        None => Some(sequence[0]),
        Some(position) => {
            let next = if backward { position.checked_sub(1) } else { (position + 1 < sequence.len()).then_some(position + 1) };
            next.map(|position| sequence[position])
        }
    }
}

/// The focus-restoration memory — upstream's `lastSeamFocusRef`. Written when
/// focus leaves the seam for the wall (the control that had it), read by
/// `resolve_seam_entry` when Tab returns. Layer-scoped like upstream's ref,
/// which is per-layer-instance.
#[derive(Clone, Debug, Default)]
pub struct SeamFocusMemory {
    pub remembered: Option<SeamControlId>,
}

impl SeamFocusMemory {
    /// Upstream writes the memory inside the Tab handler only when the focus
    /// actually sits inside the seam — a wall-side Tab never overwrites it.
    pub fn record(&mut self, control: &SeamControl) {
        self.remembered = Some(control.id.clone());
    }

    pub fn clear(&mut self) {
        self.remembered = None;
    }
}

/// The two-station focus state — upstream's wall ↔ seam toggle. `Wall` is the
/// default station; `Seam(index)` names the control holding seam focus by its
/// index in the frame's declared control list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeamStation {
    Wall,
    Seam(usize),
    /// Upstream's edge-tab fallback: the seam is folded or out-of-screen, so
    /// Tab lands on the restore tab at the screen edge (Enter reopens the
    /// seam). Not a seam control — the controls list is empty then.
    EdgeTab,
}

impl Default for SeamStation {
    fn default() -> Self {
        SeamStation::Wall
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> Vec<SeamControl> {
        vec![
            SeamControl::tab("playlists", false),
            SeamControl::tab("albums", true),
            SeamControl::filter_input(),
            SeamControl::action("rename"),
            SeamControl::action("delete-mode"),
        ]
    }

    #[test]
    fn entry_prefers_remembered_over_selected_tab() {
        let controls = controls();
        let remembered = SeamControlId::Action("delete-mode".to_string());
        assert_eq!(resolve_seam_entry(&controls, Some(&remembered)), Some(4));
    }

    #[test]
    fn entry_falls_to_selected_tab_then_first_control() {
        let controls = controls();
        // No memory: the selected tab ("albums", index 1).
        assert_eq!(resolve_seam_entry(&controls, None), Some(1));
        // No selected tab: first arrow-sequence control (tabs count — they are
        // not text-like).
        let mut plain = controls.clone();
        for control in &mut plain {
            control.selected_tab = false;
        }
        assert_eq!(resolve_seam_entry(&plain, None), Some(0));
    }

    #[test]
    fn entry_remembers_text_input_and_unfocusable_is_skipped() {
        let mut controls = controls();
        // Search shape: only the filter input remains focusable.
        for control in &mut controls {
            control.focusable = false;
        }
        controls[2].focusable = true;
        assert_eq!(resolve_seam_entry(&controls, None), Some(2));
        // A remembered control that can no longer take focus is not entered.
        let remembered = SeamControlId::Action("rename".to_string());
        assert_eq!(resolve_seam_entry(&controls, Some(&remembered)), Some(2));
    }

    #[test]
    fn step_walks_controls_only_and_never_wraps() {
        let controls = controls();
        // The filter input (index 2) is text-like: the sequence is 0,1,3,4.
        assert_eq!(resolve_seam_step(&controls, Some(1), false), Some(3));
        assert_eq!(resolve_seam_step(&controls, Some(3), true), Some(1));
        // Ends do not wrap.
        assert_eq!(resolve_seam_step(&controls, Some(4), false), None);
        assert_eq!(resolve_seam_step(&controls, Some(0), true), None);
    }

    #[test]
    fn step_from_outside_sequence_lands_on_first() {
        let controls = controls();
        // Current is the text input (not in the arrow sequence) or nothing.
        assert_eq!(resolve_seam_step(&controls, Some(2), false), Some(0));
        assert_eq!(resolve_seam_step(&controls, None, false), Some(0));
    }

    #[test]
    fn memory_records_identity_not_position() {
        let mut memory = SeamFocusMemory::default();
        memory.record(&SeamControl::action("rename"));
        // The seam re-mounts in a different order (shape change): the identity
        // still finds the control.
        let reordered = vec![
            SeamControl::action("delete-mode"),
            SeamControl::action("rename"),
        ];
        assert_eq!(resolve_seam_entry(&reordered, memory.remembered.as_ref()), Some(1));
        // Anonymous memories never survive — upstream's selector-less control.
        memory.record(&SeamControl { id: SeamControlId::Anonymous, focusable: true, text_like: false, selected_tab: false });
        assert_eq!(resolve_seam_entry(&reordered, memory.remembered.as_ref()), Some(0));
    }
}
