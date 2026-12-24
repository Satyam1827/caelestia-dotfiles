import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { scoreMatch } from "../domain/text/textMatcher.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const NAME_SHARE = 0.9;
const KEYWORD_ONLY_SCORE = 0.5;

export class SystemActionSearchProvider extends ModeSearchProvider {
  catalog;
  constructor(catalog) {
    super([QueryMode.DEFAULT]);
    this.catalog = catalog;
  }
  async search({ term }) {
    return this.catalog.findMatching(term).map((action) => this.toResult(action, term));
  }
  toResult(action, term) {
    return {
      id: `system:${action.id}`,
      title: action.name,
      kind: ResultKind.SYSTEM,
      icon: { name: action.iconName },
      score: Math.max(scoreMatch(term, action.name) * NAME_SHARE, KEYWORD_ONLY_SCORE),
      activate: () => this.catalog.activate(action.id),
    };
  }
}
