const KEYWORD_AND_TEXT = /^(\S+)\s+(\S[\s\S]*)$/;
const SEARCH_ADDRESS = /^https?:\/\/\S+$/i;
const PLACEHOLDER = "%s";
export const matchKeywordSearch = (term, searches) => {
  const [, typed = "", text = ""] = KEYWORD_AND_TEXT.exec(term.trim()) ?? [];
  const keyword = Object.keys(searches).find((key) => key.toLowerCase() === typed.toLowerCase());
  const address = keyword ? searches[keyword] : undefined;
  if (!keyword || !address) return;
  return { keyword, address, text };
};
export const buildSearchAddress = (template, text) =>
  template.replace(PLACEHOLDER, encodeURIComponent(text));
export const isValidKeyword = (keyword) => /^\S+$/.test(keyword);
export const isValidSearchAddress = (address) =>
  SEARCH_ADDRESS.test(address) && address.includes(PLACEHOLDER);
export const formatSiteName = (address) =>
  address
    .replace(/^https?:\/\//i, "")
    .replace(/^www\./i, "")
    .split(/[/?#]/)[0] ?? address;
