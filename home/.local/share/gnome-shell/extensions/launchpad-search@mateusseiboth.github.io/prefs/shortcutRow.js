import Adw from "gi://Adw";
import Gdk from "gi://Gdk";
import Gtk from "gi://Gtk";
import { gettext as _ } from "resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js";

import { classifyShortcutPress, ShortcutCapture } from "../domain/keybinding/shortcutCapture.js";
const toShortcutPress = (keyval, mask) => ({
  keyName: Gdk.keyval_name(keyval) ?? "",
  hasSuper: (mask & Gdk.ModifierType.SUPER_MASK) !== 0,
  hasControl: (mask & Gdk.ModifierType.CONTROL_MASK) !== 0,
  hasAlt: (mask & Gdk.ModifierType.ALT_MASK) !== 0,
  hasShift: (mask & Gdk.ModifierType.SHIFT_MASK) !== 0,
});

export class ShortcutRow {
  settings;
  key;
  row;
  label;
  constructor(settings, key) {
    this.settings = settings;
    this.key = key;
    this.label = new Gtk.ShortcutLabel({ disabled_text: _("Disabled"), valign: Gtk.Align.CENTER });
    const button = new Gtk.Button({ label: _("Change"), valign: Gtk.Align.CENTER });
    this.row = new Adw.ActionRow({ title: _("Shortcut"), activatable_widget: button });
    this.row.add_suffix(this.label);
    this.row.add_suffix(button);
    button.connect("clicked", () => this.openCaptureDialog());
    settings.connect(`changed::${key}`, () => this.syncLabel());
    this.syncLabel();
  }
  syncLabel() {
    this.label.set_accelerator(this.settings.get_strv(this.key)[0] ?? "");
  }
  openCaptureDialog() {
    const dialog = new Adw.AlertDialog({
      heading: _("Press the new shortcut"),
      body: _("Esc cancels. Backspace disables the shortcut."),
    });
    dialog.add_response("cancel", _("Cancel"));
    const controller = new Gtk.EventControllerKey();
    controller.connect("key-pressed", (_controller, keyval, _keycode, state) =>
      this.onKeyPressed(dialog, keyval, state),
    );
    dialog.add_controller(controller);
    dialog.connect("map", () => this.toplevelOf(dialog)?.inhibit_system_shortcuts(null));
    dialog.connect("closed", () => this.toplevelOf(dialog)?.restore_system_shortcuts());
    dialog.present(this.row);
  }
  onKeyPressed(dialog, keyval, state) {
    const mask = state & Gtk.accelerator_get_default_mod_mask();
    const lowerKeyval = Gdk.keyval_to_lower(keyval);
    const capture = classifyShortcutPress(toShortcutPress(lowerKeyval, mask));
    this.captureHandlers[capture](dialog, Gtk.accelerator_name(lowerKeyval, mask) ?? "");
    return Gdk.EVENT_STOP;
  }
  captureHandlers = {
    [ShortcutCapture.CANCEL]: (dialog) => dialog.close(),
    [ShortcutCapture.CLEAR]: (dialog) => this.save(dialog, []),
    [ShortcutCapture.INCOMPLETE]: () => {},
    [ShortcutCapture.INVALID]: (dialog) =>
      dialog.set_body(_("Use Super, Ctrl or Alt together with another key.")),
    [ShortcutCapture.ACCEPT]: (dialog, accelerator) => this.save(dialog, [accelerator]),
  };
  save(dialog, accelerators) {
    this.settings.set_strv(this.key, accelerators);
    dialog.close();
  }
  toplevelOf(widget) {
    const surface = widget.get_native()?.get_surface();
    return surface instanceof Gdk.Toplevel ? surface : null;
  }
}
