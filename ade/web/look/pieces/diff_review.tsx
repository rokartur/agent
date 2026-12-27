import { DiffReviewBody, DiffReviewRoot, DiffReviewToolbar } from "@rokartur/ui/diff-review";
import { comments, files } from "../diff-files";

// Without the bar at the bottom, which the app does not show.
export default () => (
  <div style={{ width: 1000, height: 860 }}>
    <DiffReviewRoot files={files} view="unified" readOnly defaultComments={comments}>
      <DiffReviewToolbar />
      <DiffReviewBody />
    </DiffReviewRoot>
  </div>
);
