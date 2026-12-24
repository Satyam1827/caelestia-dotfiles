export const byRelevance = (left, right) =>
  right.score - left.score || left.title.localeCompare(right.title);
