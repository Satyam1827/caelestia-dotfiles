import St from "gi://St";

export class StClipboard {
  setText(text) {
    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
  }
}
