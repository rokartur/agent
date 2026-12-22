// Draws the pictures behind an empty session (backdrop-scenes.ts) away from the window's own thread: one the size of a
// large display takes a tenth of a second or more.
import { drawScene } from "./backdrop-scenes";
import type { SceneReply, SceneRequest } from "./backdrops";

self.onmessage = ({ data }: MessageEvent<SceneRequest>) => {
  const reply: SceneReply = { ...data, cells: drawScene(data.scene, data.columns, data.rows) };
  self.postMessage(reply, { transfer: [reply.cells.buffer] });
};
