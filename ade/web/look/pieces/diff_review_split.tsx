import { DiffReview } from "@rokartur/ui/diff-review";
import { comments, files } from "../diff-files";

export default () => (
  <div style={{ width: 1200, height: 860 }}>
    <DiffReview files={files} view="split" defaultComments={comments} />
  </div>
);
