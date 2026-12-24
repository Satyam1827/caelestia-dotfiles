export const toIconProps = (icon) =>
  "gicon" in icon ? { gicon: icon.gicon } : { icon_name: icon.name };
