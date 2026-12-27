import { useFreshStart } from "../../src/fresh-start";
import { answered } from "../machines";

const nothing = () => {};

/** The notice over a message field of `width`, which it overlaps. */
function Notice({ width }: { width: number }) {
  const { banner } = useFreshStart("a", true, nothing, nothing, nothing);
  return (
    <div style={{ width, display: "flex", flexDirection: "column", paddingBottom: 25 }}>{banner}</div>
  );
}

const page = answered(
  {},
  <div style={{ display: "flex", flexDirection: "column", gap: 24, padding: 24 }}>
    {[736, 520, 420, 300].map((width) => (
      <Notice key={width} width={width} />
    ))}
  </div>,
);
export default () => page;
