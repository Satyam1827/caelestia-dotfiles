import { ResultKind } from "./searchResult.js";
const KIND_LABELS = {
  [ResultKind.APP]: (t) => t("App"),
  [ResultKind.WINDOW]: (t) => t("Window"),
  [ResultKind.CALCULATOR]: (t) => t("Calculator"),
  [ResultKind.COMMAND]: (t) => t("Command"),
  [ResultKind.FILE]: (t) => t("File"),
  [ResultKind.FOLDER]: (t) => t("Folder"),
  [ResultKind.SYSTEM]: (t) => t("System"),
  [ResultKind.WEB]: (t) => t("Web"),
  [ResultKind.BOOKMARK]: (t) => t("Bookmark"),
  [ResultKind.PROVIDER]: (t) => t("Search"),
};
export const getResultKindLabel = (kind, t) => KIND_LABELS[kind](t);
export const getResultLabel = (result, t) => result.label ?? getResultKindLabel(result.kind, t);
