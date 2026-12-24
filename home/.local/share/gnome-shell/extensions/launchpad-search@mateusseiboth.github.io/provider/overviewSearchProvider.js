import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const COVERED_PROVIDERS = new Set(["applications", "org.gnome.Calculator.desktop"]);
const TOP_SCORE = 0.6;
const SCORE_STEP = 0.05;
export const isCoveredByLauncher = (providerId) => COVERED_PROVIDERS.has(providerId);

export class OverviewSearchProvider extends ModeSearchProvider {
  provider;
  isRemote = true;
  constructor(provider) {
    super([QueryMode.DEFAULT]);
    this.provider = provider;
  }
  async search({ term }) {
    const terms = term.split(/\s+/).filter(Boolean);
    if (terms.length === 0) return [];
    const items = await this.provider.search(terms);
    return items.map((item, position) => this.toResult(item, position));
  }
  toResult(item, position) {
    return {
      id: `overview:${this.provider.id}:${item.id}`,
      title: item.name,
      subtitle: item.description || undefined,
      label: this.provider.name,
      kind: ResultKind.PROVIDER,
      icon: item.icon,
      score: TOP_SCORE - position * SCORE_STEP,
      activate: () => item.activate(),
    };
  }
}
