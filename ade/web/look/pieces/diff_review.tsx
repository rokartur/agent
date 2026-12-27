import { DiffReview } from "@rokartur/ui/diff-review";
import { comments, files } from "../diff-files";

export default () => (
  <div style={{ width: 1000, height: 860 }}>
    <DiffReview files={files} view="unified" readOnly defaultComments={comments} />
  </div>
);
