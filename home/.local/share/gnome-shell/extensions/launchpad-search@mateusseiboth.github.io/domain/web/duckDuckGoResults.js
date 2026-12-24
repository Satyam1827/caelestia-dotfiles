const SEARCH_ADDRESS = "https://html.duckduckgo.com/html/?q=";
const RESULT_LINK = /<a\b[^>]*\bclass="result__a"[^>]*>[\s\S]*?<\/a>/g;
const HREF = /\bhref="([^"]*)"/;
const LINK_TEXT = />([\s\S]*)<\/a>$/;
const REDIRECT_TARGET = /[?&]uddg=([^&]+)/;
const ENTITY = /&(#x[0-9a-f]+|#\d+|[a-z]+);/gi;
const TAG = /<[^>]*>/g;
const WEB_ADDRESS = /^https?:\/\//i;
const SEARCH_ENGINE_ADDRESS = /^https?:\/\/([^/?#]*\.)?duckduckgo\.com([/?#:]|$)/i;
const MAX_CODE_POINT = 1114111;
const NAMED_ENTITIES = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: " ",
};
const fromCodePoint = (code) =>
  Number.isInteger(code) && code >= 0 && code <= MAX_CODE_POINT ? String.fromCodePoint(code) : "";
const decodeEntity = (entity, name) => {
  if (/^#x/i.test(name)) return fromCodePoint(Number.parseInt(name.slice(2), 16));
  if (name.startsWith("#")) return fromCodePoint(Number(name.slice(1)));
  return NAMED_ENTITIES[name.toLowerCase()] ?? entity;
};
const decodeHtmlEntities = (text) =>
  text.replace(ENTITY, (entity, name) => decodeEntity(entity, name));
const decodeComponent = (text) => {
  try {
    return decodeURIComponent(text);
  } catch {
    return;
  }
};
const resolveTarget = (href) => {
  const address = decodeHtmlEntities(href);
  const redirect = REDIRECT_TARGET.exec(address)?.[1];
  const target = redirect ? decodeComponent(redirect) : address;
  if (!target || !WEB_ADDRESS.test(target) || SEARCH_ENGINE_ADDRESS.test(target)) return;
  return target;
};
const readTitle = (link) =>
  decodeHtmlEntities((LINK_TEXT.exec(link)?.[1] ?? "").replace(TAG, ""))
    .replace(/\s+/g, " ")
    .trim();
const toPage = (link) => {
  const url = resolveTarget(HREF.exec(link)?.[1] ?? "");
  const title = readTitle(link);
  if (!url || !title) return [];
  return [{ title, url }];
};
export const parseDuckDuckGoResults = (html) => {
  const seen = new Set();
  return (html.match(RESULT_LINK) ?? []).flatMap(toPage).filter((page) => {
    if (seen.has(page.url)) return false;
    seen.add(page.url);
    return true;
  });
};
export const buildDuckDuckGoUrl = (term) => `${SEARCH_ADDRESS}${encodeURIComponent(term)}`;
export const formatDisplayUrl = (url) =>
  url
    .replace(WEB_ADDRESS, "")
    .replace(/^www\./i, "")
    .replace(/\/$/, "");
