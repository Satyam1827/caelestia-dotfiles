import { CalculatorSyntaxError, tokenize, TokenType } from "./calculatorTokenizer.js";
const SIGNIFICANT_DIGITS = 12;
const MAX_FACTORIAL = 170;
const CONSTANTS = {
  pi: Math.PI,
  π: Math.PI,
  tau: Math.PI * 2,
  τ: Math.PI * 2,
  e: Math.E,
};
const FUNCTIONS = {
  sqrt: Math.sqrt,
  cbrt: Math.cbrt,
  abs: Math.abs,
  ln: Math.log,
  log: Math.log10,
  log2: Math.log2,
  exp: Math.exp,
  sin: Math.sin,
  cos: Math.cos,
  tan: Math.tan,
  asin: Math.asin,
  acos: Math.acos,
  atan: Math.atan,
  round: Math.round,
  floor: Math.floor,
  ceil: Math.ceil,
};
const factorial = (value) => {
  if (!Number.isInteger(value) || value < 0 || value > MAX_FACTORIAL) {
    throw new CalculatorSyntaxError("Fatorial só vale para inteiros de 0 a 170.");
  }
  let result = 1;
  for (let factor = 2; factor <= value; factor++) result *= factor;
  return result;
};
const BINARY_ADDITIVE = {
  "+": (left, right) => left + right,
  "-": (left, right) => left - right,
};
const BINARY_MULTIPLICATIVE = {
  "*": (left, right) => left * right,
  "/": (left, right) => left / right,
};
const UNARY_SIGNS = {
  "+": (value) => value,
  "-": (value) => -value,
};
const POWER = {
  "^": (base, exponent) => base ** exponent,
};
const POSTFIX = {
  "%": (value) => value / 100,
  "!": factorial,
};
const IMPLICIT_MULTIPLICATION_STARTERS = new Set([
  TokenType.NUMBER,
  TokenType.IDENTIFIER,
  TokenType.OPEN_PAREN,
]);

class ExpressionParser {
  tokens;
  position = 0;
  constructor(tokens) {
    this.tokens = tokens;
  }
  parse() {
    if (this.tokens.length === 0) throw new CalculatorSyntaxError("Expressão vazia.");
    const value = this.parseAdditive();
    if (this.peek()) throw new CalculatorSyntaxError(`Sobrou: ${this.peek()?.text}`);
    return value;
  }
  peek() {
    return this.tokens[this.position];
  }
  consume() {
    const token = this.tokens[this.position++];
    if (!token) throw new CalculatorSyntaxError("Expressão incompleta.");
    return token;
  }
  takeOperator(table) {
    const next = this.peek();
    if (next?.type !== TokenType.OPERATOR) return;
    const operation = table[next.text];
    if (operation === undefined) return;
    this.position++;
    return operation;
  }
  parseAdditive() {
    let value = this.parseMultiplicative();
    for (
      let add = this.takeOperator(BINARY_ADDITIVE);
      add;
      add = this.takeOperator(BINARY_ADDITIVE)
    ) {
      value = add(value, this.parseMultiplicative());
    }
    return value;
  }
  parseMultiplicative() {
    let value = this.parseUnary();
    for (;;) {
      const multiply = this.takeOperator(BINARY_MULTIPLICATIVE);
      if (multiply) {
        value = multiply(value, this.parseUnary());
        continue;
      }
      const next = this.peek();
      if (!next || !IMPLICIT_MULTIPLICATION_STARTERS.has(next.type)) return value;
      value *= this.parseUnary();
    }
  }
  parseUnary() {
    const sign = this.takeOperator(UNARY_SIGNS);
    if (!sign) return this.parsePower();
    return sign(this.parseUnary());
  }
  parsePower() {
    const base = this.parsePostfix();
    const power = this.takeOperator(POWER);
    if (!power) return base;
    return power(base, this.parseUnary());
  }
  parsePostfix() {
    let value = this.parsePrimary();
    for (let apply = this.takeOperator(POSTFIX); apply; apply = this.takeOperator(POSTFIX)) {
      value = apply(value);
    }
    return value;
  }
  parsePrimary() {
    const token = this.consume();
    const parsers = {
      [TokenType.NUMBER]: () => Number(token.text),
      [TokenType.IDENTIFIER]: () => this.parseIdentifier(token.text),
      [TokenType.OPEN_PAREN]: () => this.parseGroup(),
    };
    const parser = parsers[token.type];
    if (!parser) throw new CalculatorSyntaxError(`Inesperado: ${token.text}`);
    return parser();
  }
  parseGroup() {
    const value = this.parseAdditive();
    if (this.consume().type !== TokenType.CLOSE_PAREN)
      throw new CalculatorSyntaxError("Falta fechar parêntese.");
    return value;
  }
  parseIdentifier(name) {
    const fn = FUNCTIONS[name];
    if (fn && this.peek()?.type === TokenType.OPEN_PAREN) {
      this.consume();
      return fn(this.parseGroup());
    }
    const constant = CONSTANTS[name];
    if (constant === undefined) throw new CalculatorSyntaxError(`Desconhecido: ${name}`);
    return constant;
  }
}
const roundSignificant = (value) => Number(value.toPrecision(SIGNIFICANT_DIGITS));
const parseTokens = (expression) => {
  try {
    return tokenize(expression);
  } catch (error) {
    if (error instanceof CalculatorSyntaxError) return null;
    throw error;
  }
};
const evaluateTokens = (tokens) => {
  try {
    const value = new ExpressionParser(tokens).parse();
    if (!Number.isFinite(value)) return { ok: false };
    return { ok: true, value: roundSignificant(value) };
  } catch (error) {
    if (error instanceof CalculatorSyntaxError) return { ok: false };
    throw error;
  }
};
export const evaluateExpression = (expression) => {
  const tokens = parseTokens(expression);
  if (!tokens) return { ok: false };
  return evaluateTokens(tokens);
};
const isOperationToken = (token) =>
  token.type === TokenType.OPERATOR ||
  token.type === TokenType.OPEN_PAREN ||
  token.text in FUNCTIONS;
export const isMathExpression = (term) => {
  if (!/\d/.test(term)) return false;
  const tokens = parseTokens(term);
  if (!tokens?.some(isOperationToken)) return false;
  return evaluateTokens(tokens).ok;
};
export const detectDecimalSeparator = (expression) => (/\d,\d/.test(expression) ? "," : ".");
export const formatCalculatorNumber = (value, decimalSeparator) =>
  String(roundSignificant(value)).replace(".", decimalSeparator);
export const isConversionCandidate = (term) =>
  /\d/.test(term) && /\p{L}/u.test(term) && !evaluateExpression(term).ok;
