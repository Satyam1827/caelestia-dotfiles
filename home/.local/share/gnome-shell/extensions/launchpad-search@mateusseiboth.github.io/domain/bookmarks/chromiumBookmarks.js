export const CHROMIUM_LOCAL_STATE = "Local State";
export const CHROMIUM_BOOKMARK_FILES = ["Bookmarks", "AccountBookmarks"];
const DEFAULT_PROFILE = "Default";
const WEB_ADDRESS = /^https?:\/\//i;
const CHROMIUM_BROWSERS = [
  {
    desktopIds: ["google-chrome.desktop", "com.google.Chrome.desktop"],
    configDirectory: "google-chrome",
    flatpakId: "com.google.Chrome",
  },
  {
    desktopIds: ["google-chrome-beta.desktop", "com.google.ChromeBeta.desktop"],
    configDirectory: "google-chrome-beta",
    flatpakId: "com.google.ChromeBeta",
  },
  {
    desktopIds: ["google-chrome-unstable.desktop", "com.google.ChromeDev.desktop"],
    configDirectory: "google-chrome-unstable",
    flatpakId: "com.google.ChromeDev",
  },
  {
    desktopIds: [
      "chromium.desktop",
      "chromium-browser.desktop",
      "org.chromium.Chromium.desktop",
      "chromium_chromium.desktop",
    ],
    configDirectory: "chromium",
    flatpakId: "org.chromium.Chromium",
    snapName: "chromium",
  },
  {
    desktopIds: ["brave-browser.desktop", "com.brave.Browser.desktop", "brave_brave.desktop"],
    configDirectory: "BraveSoftware/Brave-Browser",
    flatpakId: "com.brave.Browser",
    snapName: "brave",
  },
  {
    desktopIds: ["microsoft-edge.desktop", "com.microsoft.Edge.desktop"],
    configDirectory: "microsoft-edge",
    flatpakId: "com.microsoft.Edge",
  },
  {
    desktopIds: ["vivaldi-stable.desktop", "com.vivaldi.Vivaldi.desktop"],
    configDirectory: "vivaldi",
    flatpakId: "com.vivaldi.Vivaldi",
  },
];
export const listChromiumConfigDirectories = (desktopId, directories) => {
  const browser = CHROMIUM_BROWSERS.find(({ desktopIds }) => desktopIds.includes(desktopId));
  if (!browser) return [];
  const { configDirectory, flatpakId, snapName } = browser;
  const { home, config } = directories;
  return [
    `${config}/${configDirectory}`,
    ...(flatpakId ? [`${home}/.var/app/${flatpakId}/config/${configDirectory}`] : []),
    ...(snapName
      ? [
          `${home}/snap/${snapName}/common/${configDirectory}`,
          `${home}/snap/${snapName}/current/.config/${configDirectory}`,
        ]
      : []),
  ];
};
const isRecord = (value) => typeof value === "object" && value !== null && !Array.isArray(value);
const parseJson = (text) => {
  try {
    return JSON.parse(text);
  } catch {
    return;
  }
};
const isPlainName = (name) =>
  name.length > 0 && !name.includes("/") && name !== "." && name !== "..";
export const resolveChromiumProfile = (localState) => {
  const state = parseJson(localState);
  const profile = isRecord(state) && isRecord(state.profile) ? state.profile : {};
  const lastUsed = profile.last_used;
  return typeof lastUsed === "string" && isPlainName(lastUsed) ? lastUsed : DEFAULT_PROFILE;
};
const collectBookmarks = (node, found) => {
  if (!isRecord(node)) return;
  const { type, name, url, children } = node;
  if (type === "url" && typeof url === "string" && WEB_ADDRESS.test(url)) {
    found.push({ title: typeof name === "string" && name ? name : url, url });
  }
  if (Array.isArray(children)) {
    for (const child of children) collectBookmarks(child, found);
  }
};
export const parseChromiumBookmarks = (content) => {
  const document = parseJson(content);
  if (!isRecord(document) || !isRecord(document.roots)) return [];
  const found = [];
  for (const root of Object.values(document.roots)) collectBookmarks(root, found);
  return found;
};
export const mergeBookmarks = (lists) => {
  const byUrl = new Map();
  for (const bookmark of lists.flat()) {
    if (!byUrl.has(bookmark.url)) byUrl.set(bookmark.url, bookmark);
  }
  return [...byUrl.values()];
};
