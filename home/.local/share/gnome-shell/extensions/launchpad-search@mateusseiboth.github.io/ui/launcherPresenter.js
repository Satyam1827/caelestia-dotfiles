import { LatestRequestGate } from "../domain/selection/latestRequestGate.js";
import { SelectionCursor } from "../domain/selection/selectionCursor.js";

export class LauncherPresenter {
  search;
  view;
  onError;
  results = [];
  cursor = new SelectionCursor();
  gate = new LatestRequestGate();
  hasMovedSelection = false;
  constructor(search, view, onError = () => {}) {
    this.search = search;
    this.view = view;
    this.onError = onError;
  }
  async onQueryChanged(text) {
    const token = this.gate.next();
    this.hasMovedSelection = false;
    const results = await this.searchSafely(text, (update) => {
      if (this.gate.isCurrent(token)) this.show(update);
    });
    if (!this.gate.isCurrent(token)) return;
    this.show(results);
  }
  onMoveSelection(delta) {
    this.hasMovedSelection = true;
    this.cursor.move(delta);
    this.view.renderSelection(this.cursor.index);
  }
  async onActivateSelected(newWindow = false) {
    await this.onActivateAt(this.cursor.index, newWindow);
  }
  async onActivateAt(index, newWindow = false) {
    const selected = this.results[index];
    if (!selected) return;
    this.view.close();
    try {
      if (newWindow && selected.activateInNewWindow) {
        await selected.activateInNewWindow();
        return;
      }
      await selected.activate();
    } catch (error) {
      this.onError(error);
    }
  }
  onComplete() {
    const completion = this.results[this.cursor.index]?.completion;
    if (!completion) return;
    this.view.setQueryText(completion);
  }
  onEscape(currentText) {
    if (currentText) {
      this.view.setQueryText("");
      return;
    }
    this.view.close();
  }
  reset() {
    this.gate.invalidate();
    this.show([]);
  }
  async searchSafely(text, onUpdate) {
    try {
      return await this.search(text, onUpdate);
    } catch (error) {
      this.onError(error);
      return [];
    }
  }
  show(results) {
    const selectedId = this.hasMovedSelection ? this.results[this.cursor.index]?.id : undefined;
    this.results = results;
    this.cursor.reset(results.length);
    this.cursor.select(results.findIndex((result) => result.id === selectedId));
    this.view.renderResults(results, this.cursor.index);
  }
}
