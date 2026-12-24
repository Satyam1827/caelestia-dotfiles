export const ShortcutCapture = {
  CANCEL: "cancel",
  CLEAR: "clear",
  INCOMPLETE: "incomplete",
  INVALID: "invalid",
  ACCEPT: "accept",
};
const MODIFIER_KEY =
  /^(Super|Control|Alt|Shift|Meta|Hyper)_[LR]$|^ISO_Level\d_(Shift|Latch|Lock)$|^Caps_Lock$/;
const FUNCTION_KEY = /^F\d{1,2}$/;
const hasCommandModifier = (press) => press.hasSuper || press.hasControl || press.hasAlt;
const isBare = (press) => !hasCommandModifier(press) && !press.hasShift;
const CAPTURE_RULES = [
  (press) => (MODIFIER_KEY.test(press.keyName) ? ShortcutCapture.INCOMPLETE : null),
  (press) => (isBare(press) && press.keyName === "Escape" ? ShortcutCapture.CANCEL : null),
  (press) => (isBare(press) && press.keyName === "BackSpace" ? ShortcutCapture.CLEAR : null),
  (press) => (FUNCTION_KEY.test(press.keyName) ? ShortcutCapture.ACCEPT : null),
  (press) => (hasCommandModifier(press) ? ShortcutCapture.ACCEPT : null),
];
export const classifyShortcutPress = (press) =>
  CAPTURE_RULES.reduce((decided, rule) => decided ?? rule(press), null) ?? ShortcutCapture.INVALID;
