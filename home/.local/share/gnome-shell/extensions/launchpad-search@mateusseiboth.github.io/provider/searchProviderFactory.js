import { AppSearchProvider } from "./appSearchProvider.js";
import { BookmarkSearchProvider } from "./bookmarkSearchProvider.js";
import { CalculatorSearchProvider } from "./calculatorSearchProvider.js";
import { CommandSearchProvider } from "./commandSearchProvider.js";
import { FileSearchProvider } from "./fileSearchProvider.js";
import { KeywordSearchProvider } from "./keywordSearchProvider.js";
import { isCoveredByLauncher, OverviewSearchProvider } from "./overviewSearchProvider.js";
import { SystemActionSearchProvider } from "./systemActionSearchProvider.js";
import { UnitConversionSearchProvider } from "./unitConversionSearchProvider.js";
import { WebResultsSearchProvider } from "./webResultsSearchProvider.js";
import { WebSearchProvider } from "./webSearchProvider.js";
import { WindowSearchProvider } from "./windowSearchProvider.js";
export const createSearchProviders = (deps) => {
  const launcherProviders = [
    new AppSearchProvider(deps.apps),
    new WindowSearchProvider(deps.windows, deps.translate),
    new CalculatorSearchProvider(deps.clipboard, deps.translate),
    new UnitConversionSearchProvider(deps.unitConverter, deps.clipboard, deps.translate),
    new SystemActionSearchProvider(deps.systemActions),
    new CommandSearchProvider(deps.commands, deps.translate),
    new BookmarkSearchProvider(deps.bookmarks, deps.launcher, deps.settings),
    new FileSearchProvider(deps.directories, deps.launcher, deps.homeDirectory),
    new WebSearchProvider(deps.launcher, deps.settings, deps.translate),
    new KeywordSearchProvider(deps.launcher, deps.settings, deps.translate),
    new WebResultsSearchProvider(deps.webResults, deps.launcher),
  ];
  return () => [
    ...launcherProviders,
    ...deps.overviewProviders
      .list()
      .filter((provider) => !isCoveredByLauncher(provider.id))
      .map((provider) => new OverviewSearchProvider(provider)),
  ];
};
