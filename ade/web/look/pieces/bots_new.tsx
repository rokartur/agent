import { Pages } from "./bots/web";

// The figure of a new bot is any one; the native page takes the first here too.
Math.random = () => 0;

export default () => <Pages place={{ page: "edit" }} />;
