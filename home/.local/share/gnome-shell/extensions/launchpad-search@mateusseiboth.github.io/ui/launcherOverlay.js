import Clutter from "gi://Clutter";
import Shell from "gi://Shell";
import St from "gi://St";
import { ensureActorVisibleInScrollView } from "resource:///org/gnome/shell/misc/animationUtils.js";
import { MonitorConstraint } from "resource:///org/gnome/shell/ui/layout.js";
import * as Main from "resource:///org/gnome/shell/ui/main.js";

import { PanelSurface, resolvePanelSurface } from "../domain/appearance/panelSurface.js";
import { getResultLabel } from "../domain/search/resultKindLabel.js";
import { hasBlurMyShell } from "../infra/gnome/blurProvider.js";
import { ResultRow } from "./resultRow.js";
const TOP_OFFSET_RATIO = 0.25;
const OPEN_ANIMATION_MS = 140;
const BLUR_TARGET_CLASS = "clipboard-dialog";
const ENTRY_INLINE_STYLE = "background-color: transparent; box-shadow: none; border: none;";
const PANEL_SURFACE_CLASSES = {
  [PanelSurface.GLASS]: "launcher-panel-glass",
  [PanelSurface.SOLID]: "launcher-panel-solid",
};
const KEY_ACTIONS = new Map([
  [Clutter.KEY_Escape, (listener, text) => listener.onEscape(text)],
  [Clutter.KEY_Up, (listener) => listener.onMoveSelection(-1)],
  [Clutter.KEY_KP_Up, (listener) => listener.onMoveSelection(-1)],
  [Clutter.KEY_Down, (listener) => listener.onMoveSelection(1)],
  [Clutter.KEY_KP_Down, (listener) => listener.onMoveSelection(1)],
  [Clutter.KEY_Return, (listener, _text, newWindow) => void listener.onActivateSelected(newWindow)],
  [
    Clutter.KEY_KP_Enter,
    (listener, _text, newWindow) => void listener.onActivateSelected(newWindow),
  ],
  [
    Clutter.KEY_ISO_Enter,
    (listener, _text, newWindow) => void listener.onActivateSelected(newWindow),
  ],
  [Clutter.KEY_Tab, (listener) => listener.onComplete()],
]);

export class LauncherOverlay {
  t;
  backdrop;
  monitorConstraint;
  panel;
  entry;
  separator;
  scrollView;
  resultsBox;
  rows = [];
  grab = null;
  listener = null;
  constructor(t) {
    this.t = t;
    this.entry = new St.Entry({
      style_class: "launcher-entry",
      hint_text: t("Search apps, windows, files or type a calculation"),
      can_focus: true,
      x_expand: true,
      primary_icon: new St.Icon({
        style_class: "launcher-entry-icon",
        icon_name: "edit-find-symbolic",
      }),
      style: ENTRY_INLINE_STYLE,
    });
    this.separator = new St.Widget({ style_class: "launcher-separator", visible: false });
    this.resultsBox = new St.BoxLayout({
      style_class: "launcher-results",
      orientation: Clutter.Orientation.VERTICAL,
      x_expand: true,
    });
    this.scrollView = new St.ScrollView({
      style_class: "launcher-scroll",
      hscrollbar_policy: St.PolicyType.NEVER,
      vscrollbar_policy: St.PolicyType.AUTOMATIC,
      overlay_scrollbars: true,
      child: this.resultsBox,
      visible: false,
    });
    this.panel = new St.BoxLayout({
      style_class: `launcher-panel ${BLUR_TARGET_CLASS}`,
      orientation: Clutter.Orientation.VERTICAL,
      reactive: true,
    });
    this.panel.add_child(this.entry);
    this.panel.add_child(this.separator);
    this.panel.add_child(this.scrollView);
    this.backdrop = new St.Widget({ reactive: true });
    this.monitorConstraint = new MonitorConstraint({});
    this.backdrop.add_constraint(this.monitorConstraint);
    this.backdrop.add_child(this.panel);
    this.panel.add_constraint(
      new Clutter.AlignConstraint({
        source: this.backdrop,
        align_axis: Clutter.AlignAxis.X_AXIS,
        factor: 0.5,
      }),
    );
    this.connectSignals();
  }
  attach(listener) {
    this.listener = listener;
  }
  get isOpen() {
    return this.grab !== null;
  }
  toggle() {
    if (this.isOpen) {
      this.close();
      return;
    }
    this.open();
  }
  open() {
    if (this.isOpen) return;
    if (Main.overview.visible) Main.overview.hide();
    this.placeOnCurrentMonitor();
    this.applyPanelSurface();
    Main.layoutManager.modalDialogGroup.add_child(this.backdrop);
    this.grab = Main.pushModal(this.backdrop, { actionMode: Shell.ActionMode.SYSTEM_MODAL });
    this.entry.set_text("");
    this.listener?.reset();
    this.entry.grab_key_focus();
    this.animateIn();
  }
  close() {
    if (!this.grab) return;
    Main.popModal(this.grab);
    this.grab = null;
    this.backdrop.get_parent()?.remove_child(this.backdrop);
  }
  destroy() {
    this.listener?.reset();
    this.listener = null;
    this.close();
    this.backdrop.destroy();
  }
  renderResults(results, selectedIndex) {
    this.resultsBox.destroy_all_children();
    this.rows = results.map(
      (result, index) =>
        new ResultRow(
          result,
          getResultLabel(result, this.t),
          () => void this.listener?.onActivateAt(index),
        ),
    );
    this.rows.forEach((row) => this.resultsBox.add_child(row.actor));
    const hasResults = results.length > 0;
    this.separator.visible = hasResults;
    this.scrollView.visible = hasResults;
    this.renderSelection(selectedIndex);
  }
  renderSelection(selectedIndex) {
    this.rows.forEach((row, index) => row.setSelected(index === selectedIndex));
    const selected = this.rows[selectedIndex];
    if (selected) ensureActorVisibleInScrollView(this.scrollView, selected.actor);
  }
  setQueryText(text) {
    this.entry.set_text(text);
    this.entry.clutter_text.set_cursor_position(-1);
  }
  connectSignals() {
    this.entry.clutter_text.connect(
      "text-changed",
      () => void this.listener?.onQueryChanged(this.entry.get_text()),
    );
    this.entry.clutter_text.connect("activate", () => void this.listener?.onActivateSelected());
    this.entry.clutter_text.connect("key-press-event", (_actor, event) => this.onKeyPress(event));
    this.backdrop.connect("button-press-event", (_actor, event) => this.onBackdropPress(event));
  }
  onKeyPress(event) {
    const action = KEY_ACTIONS.get(event.get_key_symbol());
    if (!action || !this.listener) return Clutter.EVENT_PROPAGATE;
    const newWindow = (event.get_state() & Clutter.ModifierType.CONTROL_MASK) !== 0;
    action(this.listener, this.entry.get_text(), newWindow);
    return Clutter.EVENT_STOP;
  }
  onBackdropPress(event) {
    const target = global.stage.get_event_actor(event);
    if (target && this.panel.contains(target)) return Clutter.EVENT_PROPAGATE;
    this.close();
    return Clutter.EVENT_STOP;
  }
  applyPanelSurface() {
    Object.values(PANEL_SURFACE_CLASSES).forEach((name) =>
      this.panel.remove_style_class_name(name),
    );
    this.panel.add_style_class_name(
      PANEL_SURFACE_CLASSES[resolvePanelSurface({ hasBlurProvider: hasBlurMyShell() })],
    );
  }
  placeOnCurrentMonitor() {
    const monitor = Main.layoutManager.currentMonitor;
    if (!monitor) return;
    this.monitorConstraint.index = monitor.index;
    this.panel.y = Math.round(monitor.height * TOP_OFFSET_RATIO);
  }
  animateIn() {
    this.panel.set_pivot_point(0.5, 0);
    this.panel.set({ opacity: 0, scaleX: 0.97, scaleY: 0.97 });
    this.panel.ease({
      opacity: 255,
      scaleX: 1,
      scaleY: 1,
      duration: OPEN_ANIMATION_MS,
      mode: Clutter.AnimationMode.EASE_OUT_QUAD,
    });
  }
}
