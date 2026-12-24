export const TokenType = {
  NUMBER: "number",
  IDENTIFIER: "identifier",
  OPERATOR: "operator",
  OPEN_PAREN: "open-paren",
  CLOSE_PAREN: "close-paren",
};

export class CalculatorSyntaxError extends Error {
  constructor(message) {
    super(message);
    this.name = new.target.name;
  }
}
const OPERATOR_ALIASES = { "×": "*", "÷": "/", "−": "-" };
const TOKEN_PATTERNS = [
  {
    type: TokenType.NUMBER,
    pattern: /^\d+(?:[.,]\d+)?/,
    normalize: (text) => text.replace(",", "."),
  },
  {
    type: TokenType.IDENTIFIER,
    pattern: /^[a-zπτ][a-z0-9]*/i,
    normalize: (text) => text.toLowerCase(),
  },
  {
    type: TokenType.OPERATOR,
    pattern: /^[+\-*/^%!×÷−]/,
    normalize: (text) => OPERATOR_ALIASES[text] ?? text,
  },
  { type: TokenType.OPEN_PAREN, pattern: /^\(/ },
  { type: TokenType.CLOSE_PAREN, pattern: /^\)/ },
];
const readToken = (rest) => {
  for (const { type, pattern, normalize } of TOKEN_PATTERNS) {
    const match = pattern.exec(rest);
    if (!match) continue;
    const text = match[0];
    return { token: { type, text: normalize ? normalize(text) : text }, consumed: text.length };
  }
  throw new CalculatorSyntaxError(`Caractere inesperado: ${rest[0]}`);
};
export const tokenize = (expression) => {
  const tokens = [];
  let rest = expression.trim();
  while (rest.length > 0) {
    const { token, consumed } = readToken(rest);
    tokens.push(token);
    rest = rest.slice(consumed).trimStart();
  }
  return tokens;
};
