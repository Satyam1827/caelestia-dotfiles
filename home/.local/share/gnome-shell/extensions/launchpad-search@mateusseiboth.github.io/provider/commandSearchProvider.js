import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const COMMAND_STRATEGIES = {
  [QueryMode.TERMINAL_COMMAND]: {
    subtitle: (t) => t("Run in terminal"),
    iconName: "utilities-terminal-symbolic",
    run: (runner, command) => runner.runInTerminal(command),
  },
  [QueryMode.BACKGROUND_COMMAND]: {
    subtitle: (t) => t("Run in background"),
    iconName: "system-run-symbolic",
    run: (runner, command) => runner.runInBackground(command),
  },
};

export class CommandSearchProvider extends ModeSearchProvider {
  runner;
  t;
  constructor(runner, t) {
    super([QueryMode.TERMINAL_COMMAND, QueryMode.BACKGROUND_COMMAND]);
    this.runner = runner;
    this.t = t;
  }
  async search({ mode, term }) {
    const strategy = COMMAND_STRATEGIES[mode];
    if (!strategy || !term) return [];
    return [
      {
        id: `command:${mode}`,
        title: term,
        subtitle: strategy.subtitle(this.t),
        kind: ResultKind.COMMAND,
        icon: { name: strategy.iconName },
        score: 1,
        activate: () => strategy.run(this.runner, term),
      },
    ];
  }
}
