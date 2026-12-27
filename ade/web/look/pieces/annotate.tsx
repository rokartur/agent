import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import { AnnotateDialog } from "../../src/annotate-dialog";

const canvas = document.createElement("canvas");
[canvas.width, canvas.height] = [200, 120];
const context = canvas.getContext("2d")!;
context.fillStyle = "rgb(32, 96, 160)";
context.fillRect(0, 0, 200, 120);
const picture = new File([await new Promise<Blob>((resolve) => canvas.toBlob((blob) => resolve(blob!)))], "shot.png", {
  type: "image/png",
});

export default () => {
  const [open, setOpen] = useState(false);
  return (
    <div className="flex items-start p-6">
      <Button onClick={() => setOpen(true)}>Draw</Button>
      {open && <AnnotateDialog file={picture} onDone={() => setOpen(false)} onCancel={() => setOpen(false)} />}
    </div>
  );
};
