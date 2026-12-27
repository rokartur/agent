//! Under the appearance page: how a message is shown on this device (`TranscriptAppearanceSettings` of
//! `settings-transcript.tsx`), and what other areas put there.
//! Adapted from T3 Code, apps/web/src/components/settings/AppearanceSettingsPanel.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::device::{Toggle, select, toggle};
use super::layout::{Group, Row, Section};
use super::{Place, others};
use crate::i18n::tr;
use crate::prefs::{self, EffortDisplay, Preferences};

pub(super) fn rows(place: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let effort = prefs::get(cx).effort_display;
    let title = tr("Effort display", cx);
    let options = vec![(EffortDisplay::Label, tr("Label", cx)), (EffortDisplay::Bars, tr("Bars", cx))];
    let choose = select(title.clone(), effort, options, false, |effort, cx| prefs::change(cx, |prefs| prefs.effort_display = effort));
    let mut display = Row::new(title).id("effort-display").description(tr("Show reasoning effort in the composer as a label or bars.", cx)).control(choose);
    if effort != Preferences::default().effort_display {
        display = display.reset(tr("Reset effort display to default", cx), |_, cx| prefs::change(cx, |prefs| prefs.effort_display = Preferences::default().effort_display));
    }
    let math = Toggle {
        id: "math-rendering",
        title: "Render math",
        description: "Typeset LaTeX math, such as $x^2$ or \\[x^2\\], in messages. The composer keeps TeX source editable.",
        name: None,
        reset: Some("Reset math rendering to default"),
        on: |prefs| &mut prefs.math,
    };
    let wrap = Toggle {
        id: "word-wrap",
        title: "Word wrap",
        description: "Wrap long lines in code blocks by default.",
        name: Some("Wrap code blocks by default"),
        reset: Some("Reset word wrapping to default"),
        on: |prefs| &mut prefs.word_wrap,
    };
    let group = Group::new().child(display).child(toggle(math, false, window, cx)).child(toggle(wrap, false, window, cx));
    let messages = Section::new(tr("Messages", cx)).hidden().child(group);
    vec![messages.into_any_element(), others::agent_defaults("appearance", false, place, window, cx), others::thread_row_layout(window, cx)]
}
