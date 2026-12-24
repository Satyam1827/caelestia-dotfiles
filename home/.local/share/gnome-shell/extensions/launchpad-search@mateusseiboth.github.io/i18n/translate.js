export const formatMessage = (template, ...args) => {
  let next = 0;
  return template.replace(/%s/g, () => args[next++] ?? "");
};
