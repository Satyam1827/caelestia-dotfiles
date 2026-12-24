import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { buildSearchAddress } from "../domain/web/keywordSearch.js";
import { formatMessage } from "../i18n/translate.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const SCORE_BY_MODE = {
  [QueryMode.WEB]: 1,
  [QueryMode.DEFAULT]: 0.01,
};

export class WebSearchProvider extends ModeSearchProvider {
  launcher;
  settings;
  t;
  constructor(launcher, settings, t) {
    super([QueryMode.WEB, QueryMode.DEFAULT]);
    this.launcher = launcher;
    this.settings = settings;
    this.t = t;
  }
  async search({ mode, term }) {
    if (!term) return [];
    return [
      {
        id: "web:search",
        title: formatMessage(this.t("Search the web for “%s”"), term),
        kind: ResultKind.WEB,
        icon: { name: "web-browser-symbolic" },
        score: SCORE_BY_MODE[mode] ?? 0,
        activate: () => this.launcher.openUri(buildSearchAddress(this.settings.searchUrl(), term)),
      },
    ];
  }
}
