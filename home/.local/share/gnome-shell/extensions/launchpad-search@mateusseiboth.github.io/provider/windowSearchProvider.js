import { QueryMode } from "../domain/query/queryParser.js";
import { byRelevance } from "../domain/search/resultOrdering.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { scoreBestField } from "../domain/text/textMatcher.js";
import { formatMessage } from "../i18n/translate.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const MATCH_SHARE = 0.95;

export class WindowSearchProvider extends ModeSearchProvider {
  catalog;
  t;
  constructor(catalog, t) {
    super([QueryMode.DEFAULT]);
    this.catalog = catalog;
    this.t = t;
  }
  async search({ term }) {
    return this.catalog
      .list()
      .flatMap((window) => this.toResult(window, term))
      .sort(byRelevance);
  }
  toResult(window, term) {
    const match = scoreBestField(term, [
      { value: window.title, weight: 0.9 },
      { value: window.appName, weight: 0.85 },
    ]);
    if (match <= 0) return [];
    return [
      {
        id: `window:${window.id}`,
        title: window.title,
        subtitle: formatMessage(this.t("Switch to %s"), window.appName),
        kind: ResultKind.WINDOW,
        icon: window.icon,
        score: match * MATCH_SHARE,
        activate: () => this.catalog.focus(window.id),
      },
    ];
  }
}
