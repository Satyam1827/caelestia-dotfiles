export const PanelSurface = {
  GLASS: "glass",
  SOLID: "solid",
};
export const resolvePanelSurface = ({ hasBlurProvider }) =>
  hasBlurProvider ? PanelSurface.GLASS : PanelSurface.SOLID;
