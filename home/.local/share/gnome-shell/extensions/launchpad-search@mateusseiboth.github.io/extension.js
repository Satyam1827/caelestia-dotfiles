import { Extension } from "resource:///org/gnome/shell/extensions/extension.js";

import { LauncherSession } from "./app/launcherSession.js";
export default class LauncherExtension extends Extension {
  session = null;
  enable() {
    this.session = new LauncherSession(this.getSettings(), (message) => this.gettext(message));
    this.session.start();
  }
  disable() {
    this.session?.stop();
    this.session = null;
  }
}
