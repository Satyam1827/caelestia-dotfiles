import {
  detectDecimalSeparator,
  evaluateExpression,
  formatCalculatorNumber,
  isMathExpression,
} from "../domain/calculator/calculator.js";
import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const CALCULATOR_SCORE = 0.97;
const EXPRESSION_GUARDS = {
  [QueryMode.DEFAULT]: isMathExpression,
  [QueryMode.CALCULATOR]: () => true,
};

export class CalculatorSearchProvider extends ModeSearchProvider {
  clipboard;
  t;
  constructor(clipboard, t) {
    super([QueryMode.DEFAULT, QueryMode.CALCULATOR]);
    this.clipboard = clipboard;
    this.t = t;
  }
  async search({ mode, term }) {
    if (!EXPRESSION_GUARDS[mode]?.(term)) return [];
    const result = evaluateExpression(term);
    if (!result.ok) return [];
    const formatted = formatCalculatorNumber(result.value, detectDecimalSeparator(term));
    return [
      {
        id: "calculator:result",
        title: formatted,
        subtitle: this.t("Press Enter to copy the result"),
        kind: ResultKind.CALCULATOR,
        icon: { name: "accessories-calculator-symbolic" },
        score: CALCULATOR_SCORE,
        activate: () => this.clipboard.setText(formatted),
      },
    ];
  }
}
