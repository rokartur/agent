// Agent and model provider marks from lobehub/lobe-icons 1.107 (MIT, ade/assets/brands/LICENSE); agent.svg is ADE's own.
const urls = import.meta.glob<string>("../../assets/brands/*.svg", { eager: true, query: "?url", import: "default" });

export const brands = Object.fromEntries(
  Object.entries(urls).map(([path, url]) => [path.slice(path.lastIndexOf("/") + 1, -".svg".length), url]),
);
