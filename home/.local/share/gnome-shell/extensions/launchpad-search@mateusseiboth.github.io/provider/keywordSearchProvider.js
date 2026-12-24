import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import {
  buildSearchAddress,
  formatSiteName,
  matchKeywordSearch,
} from "../domain/web/keywordSearch.js";
import { formatMessage } from "../i18n/translate.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const KEYWORD_SEARCH_SCORE = 1;

export class KeywordSearchProvider extends ModeSearchProvider {
  launcher;
  settings;
  t;
  constructor(launcher, settings, t) {
    super([QueryMode.DEFAULT]);
    this.launcher = launcher;
    this.settings = settings;
    this.t = t;
  }
  async search({ term }) {
    const match = matchKeywordSearch(term, this.settings.keywordSearches());
    if (!match) return [];
    const address = buildSearchAddress(match.address, match.text);
    return [
      {
        id: `keyword:${match.keyword}`,
        title: formatMessage(
          this.t("Search %s for “%s”"),
          formatSiteName(match.address),
          match.text,
        ),
        kind: ResultKind.WEB,
        icon: { name: "web-browser-symbolic" },
        score: KEYWORD_SEARCH_SCORE,
        activate: () => this.launcher.openUri(address),
      },
    ];
  }
}
