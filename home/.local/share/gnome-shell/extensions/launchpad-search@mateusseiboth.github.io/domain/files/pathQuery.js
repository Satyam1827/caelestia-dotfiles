const expandHome = (path, home) => {
  if (path === "~") return `${home}/`;
  if (path.startsWith("~/")) return `${home}${path.slice(1)}`;
  return path;
};
const withoutTrailingSlash = (path) => (path.length > 1 ? path.replace(/\/+$/, "") : path);
export const parsePathQuery = (term, home) => {
  const expanded = expandHome(term, home);
  const lastSlash = expanded.lastIndexOf("/");
  const directory = expanded.slice(0, lastSlash + 1) || "/";
  return { directory: withoutTrailingSlash(directory), partial: expanded.slice(lastSlash + 1) };
};
export const joinPath = (directory, name) =>
  directory === "/" ? `/${name}` : `${directory}/${name}`;
export const abbreviateHome = (path, home) => {
  if (path === home) return "~";
  if (path.startsWith(`${home}/`)) return `~${path.slice(home.length)}`;
  return path;
};
