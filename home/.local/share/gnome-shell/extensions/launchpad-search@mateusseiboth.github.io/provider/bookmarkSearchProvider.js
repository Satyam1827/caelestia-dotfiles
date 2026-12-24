import { QueryMode } from "../domain/query/queryParser.js";
import { byRelevance } from "../domain/search/resultOrdering.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { scoreBestField } from "../domain/text/textMatcher.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const BOOKMARK_SHARE = 0.9;
const MIN_MATCH = 0.45;
const MAX_BOOKMARKS = 5;
const HOST = /^https?:\/\/(?:www\.)?([^/:?#]+)/i;
const hostOf = (url) => HOST.exec(url)?.[1];

export class BookmarkSearchProvider extends ModeSearchProvider {
  catalog;
  launcher;
  settings;
  constructor(catalog, launcher, settings) {
    super([QueryMode.DEFAULT]);
    this.catalog = catalog;
    this.launcher = launcher;
    this.settings = settings;
  }
  async search({ term }) {
    if (!this.settings.searchBookmarks()) return [];
    const bookmarks = await this.catalog.list();
    return bookmarks
      .flatMap((bookmark) => this.toResult(bookmark, term))
      .sort(byRelevance)
      .slice(0, MAX_BOOKMARKS);
  }
  toResult(bookmark, term) {
    const match = scoreBestField(term, [
      { value: bookmark.title, weight: 1 },
      { value: hostOf(bookmark.url), weight: 0.8 },
    ]);
    if (match < MIN_MATCH) return [];
    return [
      {
        id: `bookmark:${bookmark.url}`,
        title: bookmark.title,
        subtitle: bookmark.url,
        kind: ResultKind.BOOKMARK,
        icon: { name: "user-bookmarks-symbolic" },
        score: match * BOOKMARK_SHARE,
        activate: () => this.launcher.openUri(bookmark.url),
      },
    ];
  }
}
