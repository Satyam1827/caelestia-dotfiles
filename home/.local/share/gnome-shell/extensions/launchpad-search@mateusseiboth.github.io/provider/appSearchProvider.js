import { QueryMode } from "../domain/query/queryParser.js";
import { byRelevance } from "../domain/search/resultOrdering.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { scoreBestField } from "../domain/text/textMatcher.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const MATCH_SHARE = 0.95;
const USAGE_SHARE = 0.05;
const buildFields = (app) => [
  { value: app.name, weight: 1 },
  { value: app.genericName, weight: 0.8 },
  ...app.keywords.map((keyword) => ({ value: keyword, weight: 0.8 })),
  { value: app.executable, weight: 0.7 },
  { value: app.description, weight: 0.5 },
];

export class AppSearchProvider extends ModeSearchProvider {
  catalog;
  constructor(catalog) {
    super([QueryMode.DEFAULT]);
    this.catalog = catalog;
  }
  async search({ term }) {
    return this.catalog
      .list()
      .flatMap((app) => this.toResult(app, scoreBestField(term, buildFields(app))))
      .sort(byRelevance);
  }
  toResult(app, match) {
    if (match <= 0) return [];
    return [
      {
        id: `app:${app.id}`,
        title: app.name,
        subtitle: app.description,
        kind: ResultKind.APP,
        icon: app.icon,
        score: match * MATCH_SHARE + app.usage * USAGE_SHARE,
        activate: () => this.catalog.launch(app.id),
        activateInNewWindow: () => this.catalog.launchNewWindow(app.id),
      },
    ];
  }
}
