const DIACRITICS = /[̀-ͯ]/g;
const WORD_SEPARATORS = /[\s\-_.;,/()]+/;
export const normalizeText = (text) =>
  text.normalize("NFD").replace(DIACRITICS, "").toLowerCase().replace(/\s+/g, " ").trim();
const splitWords = (text) => text.split(WORD_SEPARATORS).filter(Boolean);
const coverageBonus = (context, range) => range * (context.term.length / context.candidate.length);
const matchExact = ({ term, candidate }) => (term === candidate ? 1 : 0);
const matchPrefix = (context) =>
  context.candidate.startsWith(context.term) ? 0.85 + coverageBonus(context, 0.1) : 0;
const matchWordPrefix = (context) =>
  context.words.some((word) => word.startsWith(context.term))
    ? 0.7 + coverageBonus(context, 0.1)
    : 0;
const matchAllWords = ({ term, words }) => {
  const parts = term.split(" ");
  if (parts.length < 2) return 0;
  const isEveryPartFound = parts.every((part) => words.some((word) => word.startsWith(part)));
  return isEveryPartFound ? 0.65 : 0;
};
const matchSubstring = (context) =>
  context.candidate.includes(context.term) ? 0.5 + coverageBonus(context, 0.1) : 0;
const matchAcronym = ({ term, words }) => {
  if (words.length < 2) return 0;
  const initials = words.map((word) => word[0]).join("");
  return initials.startsWith(term) ? 0.45 : 0;
};
const matchSubsequence = ({ term, candidate }) => {
  let position = -1;
  let first = -1;
  for (const char of term) {
    position = candidate.indexOf(char, position + 1);
    if (position < 0) return 0;
    if (first < 0) first = position;
  }
  const span = position - first + 1;
  return 0.3 * (term.length / span);
};
const MATCH_RULES = [
  matchExact,
  matchPrefix,
  matchWordPrefix,
  matchAllWords,
  matchSubstring,
  matchAcronym,
  matchSubsequence,
];
export const scoreMatch = (rawTerm, rawCandidate) => {
  const term = normalizeText(rawTerm);
  const candidate = normalizeText(rawCandidate);
  if (!term || !candidate) return 0;
  const context = { term, candidate, words: splitWords(candidate) };
  for (const rule of MATCH_RULES) {
    const score = rule(context);
    if (score > 0) return Math.min(score, 1);
  }
  return 0;
};
export const scoreBestField = (term, fields) =>
  fields.reduce((best, { value, weight }) => {
    if (!value) return best;
    return Math.max(best, scoreMatch(term, value) * weight);
  }, 0);
