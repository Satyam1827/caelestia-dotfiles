import { parseQuery, QueryMode } from "../domain/query/queryParser.js";
import { byRelevance } from "../domain/search/resultOrdering.js";
const MINIMUM_LIMIT_BY_MODE = {
  [QueryMode.WEB]: 11,
};
const keepBestPerId = (results) => {
  const best = new Map();
  for (const result of results) {
    const existing = best.get(result.id);
    if (existing && existing.score >= result.score) continue;
    best.set(result.id, result);
  }
  return [...best.values()];
};
const listIds = (results) =>
  results.map((result) => result.id).join(`
`);

export class SearchService {
  providers;
  limit;
  onProviderError;
  constructor(providers, limit, onProviderError = () => {}) {
    this.providers = providers;
    this.limit = limit;
    this.onProviderError = onProviderError;
  }
  async search(raw, onUpdate = () => {}) {
    const query = parseQuery(raw);
    if (!query.term) return [];
    const active = this.providers().filter((provider) => provider.answers(query.mode));
    const remote = active.filter((provider) => provider.isRemote);
    const local = active.filter((provider) => !provider.isRemote);
    const collected = [];
    let pendingRemote = remote.length;
    let hasLocalResults = false;
    let shown;
    const publish = () => {
      if (!hasLocalResults || pendingRemote === 0) return;
      const ranked = this.rank(collected, query.mode);
      const ids = listIds(ranked);
      if (ids === shown) return;
      shown = ids;
      onUpdate(ranked);
    };
    const remoteDone = Promise.all(
      remote.map(async (provider) => {
        const results = await this.searchSafely(provider, query);
        collected.push(...results);
        pendingRemote -= 1;
        publish();
      }),
    );
    const localResults = await Promise.all(
      local.map((provider) => this.searchSafely(provider, query)),
    );
    collected.push(...localResults.flat());
    hasLocalResults = true;
    publish();
    await remoteDone;
    return this.rank(collected, query.mode);
  }
  async searchSafely(provider, query) {
    try {
      return await provider.search(query);
    } catch (error) {
      this.onProviderError(error);
      return [];
    }
  }
  rank(results, mode) {
    return keepBestPerId(results)
      .sort(byRelevance)
      .slice(0, Math.max(this.limit(), MINIMUM_LIMIT_BY_MODE[mode] ?? 0));
  }
}
