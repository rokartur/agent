//! Where the composer folds (`composer-layout.ts`), after T3 Code's `ChatComposer.tsx`, `CompactComposerControlsMenu.tsx`
//! and `BranchToolbar.logic.ts`.
//!
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

/// A composer narrower than this shows its pickers as one menu. It measures itself: a narrow pane in a wide window
/// folds too.
pub const COMPACT_WIDTH: f32 = 620.;

/// The window width under which a resting composer is one line.
pub const NARROW_VIEW: f32 = 640.;

/// What decides whether the composer is the one-line row.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rest<'a> {
    pub narrow: bool,
    /// The focus is in the composer or in a menu it opened.
    pub focused: bool,
    pub text: &'a str,
    /// The draft takes more than one row of the field.
    pub wrapped: bool,
    pub files: usize,
    pub request: bool,
    pub dictating: bool,
    /// A queued message is being edited.
    pub editing: bool,
}

/// Only a composer at rest folds: focus opens it, and a draft of several lines, files, an agent's question, dictation
/// or a queued message being edited keep it open.
pub fn collapses(rest: Rest) -> bool {
    rest.narrow && !(rest.focused || rest.request || rest.dictating || rest.editing || rest.files > 0 || rest.wrapped || rest.text.contains('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_composer_at_rest_in_a_narrow_view_folds() {
        let rest = Rest { narrow: true, text: "one line", ..Rest::default() };
        assert!(collapses(rest));
        for open in [
            Rest { narrow: false, ..rest },
            Rest { focused: true, ..rest },
            Rest { text: "two\nlines", ..rest },
            Rest { wrapped: true, ..rest },
            Rest { files: 1, ..rest },
            Rest { request: true, ..rest },
            Rest { dictating: true, ..rest },
            Rest { editing: true, ..rest },
        ] {
            assert!(!collapses(open), "{open:?}");
        }
    }
}
