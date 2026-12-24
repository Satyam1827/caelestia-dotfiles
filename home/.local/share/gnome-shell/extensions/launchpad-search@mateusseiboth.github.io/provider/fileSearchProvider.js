import { abbreviateHome, joinPath, parsePathQuery } from "../domain/files/pathQuery.js";
import { QueryMode } from "../domain/query/queryParser.js";
import { byRelevance } from "../domain/search/resultOrdering.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { scoreMatch } from "../domain/text/textMatcher.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const FOLDER_BONUS = 0.5;
const MATCH_SHARE = 0.5;
const EMPTY_PARTIAL_MATCH = 1;
const roundToBand = (score) => Math.round(score * 10) / 10;
const isHidden = (entry) => entry.name.startsWith(".");

export class FileSearchProvider extends ModeSearchProvider {
  reader;
  launcher;
  home;
  constructor(reader, launcher, home) {
    super([QueryMode.FILES]);
    this.reader = reader;
    this.launcher = launcher;
    this.home = home;
  }
  async search({ term }) {
    const { directory, partial } = parsePathQuery(term, this.home);
    const entries = await this.readEntries(directory);
    const showsHidden = partial.startsWith(".");
    return entries
      .filter((entry) => showsHidden || !isHidden(entry))
      .flatMap((entry) => this.toResult(entry, directory, partial))
      .sort(byRelevance);
  }
  async readEntries(directory) {
    try {
      return await this.reader.list(directory);
    } catch {
      return [];
    }
  }
  toResult(entry, directory, partial) {
    const match = partial ? scoreMatch(partial, entry.name) : EMPTY_PARTIAL_MATCH;
    if (match <= 0) return [];
    const path = joinPath(directory, entry.name);
    const display = abbreviateHome(path, this.home);
    return [
      {
        id: `file:${path}`,
        title: entry.name,
        subtitle: display,
        kind: entry.isDirectory ? ResultKind.FOLDER : ResultKind.FILE,
        icon: entry.icon,
        score: (entry.isDirectory ? FOLDER_BONUS : 0) + roundToBand(match) * MATCH_SHARE,
        completion: entry.isDirectory ? `${display}/` : display,
        activate: () => this.launcher.openPath(path),
      },
    ];
  }
}
