import { isConversionCandidate } from "../domain/calculator/calculator.js";
import { QueryMode } from "../domain/query/queryParser.js";
import { ResultKind } from "../domain/search/searchResult.js";
import { ModeSearchProvider } from "./modeSearchProvider.js";
const CONVERSION_SCORE = 0.97;

export class UnitConversionSearchProvider extends ModeSearchProvider {
  converter;
  clipboard;
  t;
  isRemote = true;
  constructor(converter, clipboard, t) {
    super([QueryMode.DEFAULT, QueryMode.CALCULATOR]);
    this.converter = converter;
    this.clipboard = clipboard;
    this.t = t;
  }
  async search({ term }) {
    if (!isConversionCandidate(term)) return [];
    const converted = await this.converter.convert(term);
    if (!converted) return [];
    return [
      {
        id: "calculator:conversion",
        title: converted,
        subtitle: this.t("Press Enter to copy the result"),
        kind: ResultKind.CALCULATOR,
        icon: { name: "accessories-calculator-symbolic" },
        score: CONVERSION_SCORE,
        activate: () => this.clipboard.setText(converted),
      },
    ];
  }
}
