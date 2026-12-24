import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { formatDisplayUrl } from "../domain/web/duckDuckGoResults.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const RESULT_COUNT = 10;
const TOP_SCORE = 0.9;
const SCORE_STEP = 0.01;

export class WebResultsSearchProvider extends ModeSearchProvider {
  client;
  launcher;
  isRemote = true;
  constructor(client, launcher) {
    super([QueryMode.WEB]);
    this.client = client;
    this.launcher = launcher;
  }
  async search({ term }) {
    if (!term) return [];
    const pages = await this.client.find(term);
    return pages.slice(0, RESULT_COUNT).map((page, position) => this.toResult(page, position));
  }
  toResult(page, position) {
    return {
      id: `web:page:${page.url}`,
      title: page.title,
      subtitle: formatDisplayUrl(page.url),
      kind: ResultKind.WEB,
      icon: { name: "web-browser-symbolic" },
      score: TOP_SCORE - position * SCORE_STEP,
      activate: () => this.launcher.openUri(page.url),
    };
  }
}
