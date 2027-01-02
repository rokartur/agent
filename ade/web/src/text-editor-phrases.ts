import { EditorState } from "@codemirror/state";
import { translate } from "./internationalization";

/** CodeMirror's own words in this window's language, for an editor opened now. */
export const editorPhrases = () =>
  EditorState.phrases.of({
    "Go to line": translate("Go to line"),
    go: translate("Go"),
    close: translate("Close"),
    "Fold line": translate("Fold line"),
    "Unfold line": translate("Unfold line"),
    "folded code": translate("folded code"),
    unfold: translate("unfold"),
    "Folded lines": translate("Folded lines"),
    "Unfolded lines": translate("Unfolded lines"),
    to: translate("to"),
  });
