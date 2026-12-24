import * as SystemActions from "resource:///org/gnome/shell/misc/systemActions.js";
const tokenize = (term) => term.toLowerCase().split(/\s+/).filter(Boolean);

export class ShellSystemActionCatalog {
  actions = SystemActions.getDefault();
  findMatching(term) {
    return this.actions.getMatchingActions(tokenize(term)).map((id) => ({
      id,
      name: this.actions.getName(id),
      iconName: this.actions.getIconName(id),
    }));
  }
  activate(id) {
    this.actions.activateAction(id);
  }
}
