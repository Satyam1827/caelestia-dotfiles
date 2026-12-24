import GLib from "gi://GLib";
import Meta from "gi://Meta";
import Shell from "gi://Shell";
import * as Main from "resource:///org/gnome/shell/ui/main.js";

import { ChromiumBookmarkCatalog } from "../infra/gnome/chromiumBookmarkCatalog.js";
import { DuckDuckGoClient } from "../infra/gnome/duckDuckGoClient.js";
import { GioDirectoryReader } from "../infra/gnome/gioDirectoryReader.js";
import { GnomeCalculatorConverter } from "../infra/gnome/gnomeCalculatorConverter.js";
import { SettingsKey } from "../infra/gnome/settingsKeys.js";
import { ShellAppCatalog } from "../infra/gnome/shellAppCatalog.js";
import { ShellCommandRunner } from "../infra/gnome/shellCommandRunner.js";
import { ShellLauncher } from "../infra/gnome/shellLauncher.js";
import { ShellOverviewProviderCatalog } from "../infra/gnome/shellOverviewProviderCatalog.js";
import { ShellSystemActionCatalog } from "../infra/gnome/shellSystemActionCatalog.js";
import { ShellWindowCatalog } from "../infra/gnome/shellWindowCatalog.js";
import { StClipboard } from "../infra/gnome/stClipboard.js";
import { createSearchProviders } from "../provider/searchProviderFactory.js";
import { SearchService } from "../service/searchService.js";
import { LauncherOverlay } from "../ui/launcherOverlay.js";
import { LauncherPresenter } from "../ui/launcherPresenter.js";
import { toggleShortcut } from "./shortcutToggle.js";
const describeError = (error) => (error instanceof Error ? error.message : String(error));

export class LauncherSession {
  settings;
  t;
  apps = new ShellAppCatalog();
  webResults = new DuckDuckGoClient();
  unitConverter = new GnomeCalculatorConverter();
  overviewProviders = new ShellOverviewProviderCatalog();
  overlay;
  constructor(settings, t) {
    this.settings = settings;
    this.t = t;
    this.overlay = new LauncherOverlay(t);
    const providers = createSearchProviders({
      apps: this.apps,
      bookmarks: new ChromiumBookmarkCatalog(),
      windows: new ShellWindowCatalog(),
      systemActions: new ShellSystemActionCatalog(),
      directories: new GioDirectoryReader(),
      launcher: new ShellLauncher(),
      clipboard: new StClipboard(),
      commands: new ShellCommandRunner(),
      webResults: this.webResults,
      unitConverter: this.unitConverter,
      overviewProviders: this.overviewProviders,
      settings: {
        searchUrl: () => settings.get_string(SettingsKey.WEB_SEARCH_URL),
        keywordSearches: () => settings.get_value(SettingsKey.KEYWORD_SEARCHES).deepUnpack(),
        searchBookmarks: () => settings.get_boolean(SettingsKey.SEARCH_BOOKMARKS),
      },
      homeDirectory: GLib.get_home_dir(),
      translate: t,
    });
    const service = new SearchService(
      providers,
      () => settings.get_int(SettingsKey.MAX_RESULTS),
      (error) => console.warn(`[launchpad-search] search provider failed: ${describeError(error)}`),
    );
    const presenter = new LauncherPresenter(
      (raw, onUpdate) => service.search(raw, onUpdate),
      this.overlay,
      (error) => this.notifyError(error),
    );
    this.overlay.attach(presenter);
  }
  start() {
    Main.wm.addKeybinding(
      SettingsKey.TOGGLE_LAUNCHER,
      this.settings,
      Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
      Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW | Shell.ActionMode.SYSTEM_MODAL,
      () => {
        if (!toggleShortcut(Main.actionMode === Shell.ActionMode.SYSTEM_MODAL, this.overlay.isOpen))
          return;
        this.overlay.toggle();
      },
    );
  }
  stop() {
    Main.wm.removeKeybinding(SettingsKey.TOGGLE_LAUNCHER);
    this.overlay.destroy();
    this.apps.destroy();
    this.webResults.destroy();
    this.unitConverter.destroy();
    this.overviewProviders.destroy();
  }
  notifyError(error) {
    Main.notifyError(this.t("Could not open the result"), describeError(error));
  }
}
