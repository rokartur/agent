const windows = (path: string) => /^([a-z]:([\\/]|$)|\\\\)/i.test(path);

const plain = (path: string) => {
  const slashes = windows(path) ? path.replaceAll("\\", "/").toLowerCase() : path;
  return slashes.replace(/^(.+?)\/+$/, "$1");
};

/** Whether two saved paths name one folder. Links are followed in Rust, when the thread moves. */
export const sameFolder = (a: string, b: string) => plain(a) === plain(b);
