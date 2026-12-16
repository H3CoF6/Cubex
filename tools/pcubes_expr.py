"""Bounded parser for the numeric declarations used in pCubes geometry."""
import math
import operator
import re


class Unsupported(ValueError):
    pass


def number(value):
    if isinstance(value, str) or not math.isfinite(value):
        raise Unsupported("expected finite number")
    return float(value)


def integer(value):
    value = number(value)
    if not value.is_integer():
        raise Unsupported("expected integer")
    return int(value)


FUNCTIONS = {
    "abs": abs, "sqrt": math.sqrt, "sqr": lambda x: x*x,
    "sin": math.sin, "cos": math.cos, "tan": math.tan,
    "arcsin": math.asin, "arccos": math.acos, "arctan": math.atan, "arctan2": math.atan2,
    "exp": math.exp, "ln": math.log, "intpower": lambda x, y: math.pow(x, round(y)),
    "min": min, "max": max, "int": math.trunc, "trunc": math.trunc,
    "frac": lambda x: math.modf(x)[0], "round": round, "ceil": math.ceil, "floor": math.floor,
}
OPS = {
    "+": (1, operator.add), "-": (1, operator.sub),
    "*": (2, operator.mul), "/": (2, operator.truediv),
    "div": (2, lambda x, y: math.trunc(integer(x) / integer(y))),
    "mod": (2, lambda x, y: math.fmod(integer(x), integer(y))),
    "^": (3, math.pow),
}
TOKEN = re.compile(r"\s+|//[^\n]*|'[^'\n]*'|[a-zA-Z_]\w*|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?|:=|.")
NAME = re.compile(r"[a-z_]\w*")


class Parser:
    def __init__(self, text, env):
        self.env = env
        self.tokens = [t if t.startswith("'") else t.lower() for t in TOKEN.findall(text)
                       if not t.isspace() and not t.startswith("//")]
        self.i = 0

    def peek(self):
        return self.tokens[self.i] if self.i < len(self.tokens) else ""

    def take(self, expected=None):
        token = self.peek()
        if not token or (expected is not None and token != expected):
            raise Unsupported(f"expected {expected or 'expression'}, got {token!r}")
        self.i += 1
        return token

    def accept(self, token):
        if self.peek() == token:
            self.take()
            return True
        return False

    def variable(self, name):
        if not NAME.fullmatch(name):
            raise Unsupported("invalid variable name")
        if self.accept("["):
            name += f"[{integer(self.expr())}]"
            self.take("]")
        return name

    def atom(self):
        t = self.take()
        if t == "(":
            value = self.expr()
            self.take(")")
            return value
        if t.startswith("'"):
            if not re.fullmatch("'[0-9a-fA-F]{6}'", t):
                raise Unsupported("expected RGB literal")
            return t[1:-1].upper()
        if t[0].isdigit() or t.startswith("."):
            return number(float(t))
        if self.accept("("):
            if t not in FUNCTIONS:
                raise Unsupported(f"unsupported function {t}")
            args = [number(self.expr())]
            while self.accept(","):
                args.append(number(self.expr()))
            self.take(")")
            if len(args) != (2 if t in ("arctan2", "intpower", "min", "max") else 1):
                raise Unsupported(f"invalid argument count for {t}")
            return number(FUNCTIONS[t](*args))
        name = self.variable(t)
        if name not in self.env.values:
            raise Unsupported(f"undefined variable {name}")
        return self.env.values[name]

    def expr(self, precedence=1):
        # uScript.Level5 applies unary signs to a term. Level7 folds ^ to the left.
        if precedence == 1 and self.peek() in ("+", "-"):
            sign = self.take()
            value = number(self.expr(2)) * (-1 if sign == "-" else 1)
        else:
            value = self.atom()
        while self.peek() in OPS:
            level, op = OPS[self.peek()]
            if level < precedence:
                break
            self.take()
            value = number(op(number(value), number(self.expr(level+1))))
        return value

    def body(self, enabled):
        block = self.accept("begin")
        if not enabled:
            depth = int(block)
            while depth or self.peek() != ";":
                t = self.take()
                depth += (t == "begin") - (t == "end")
            self.take(";")
        elif block:
            while not self.accept("end"):
                self.statement()
            self.take(";")
        else:
            self.statement()

    def statement(self):
        self.env.consume()
        if self.accept("include"):
            path = self.take()
            self.take(";")
            if not re.fullmatch(r"'Figures\\Scripts\\[\w ]+\.inc'", path, re.I):
                raise Unsupported("unsupported include path")
            if self.env.include is None:
                raise Unsupported("no include directory")
            self.env.script(self.env.include(path[1:-1].split("\\")[-1]))
        elif self.accept("if"):
            self.take("not")
            self.take("varexists")
            self.take("(")
            key = self.take()
            if not re.fullmatch(r"'\w+(?:\[\d+\])?'", key):
                raise Unsupported("invalid VarExists argument")
            self.take(")")
            self.take("then")
            self.body(key[1:-1].lower() not in self.env.values)
        elif self.accept("inc"):
            self.take("(")
            name = self.variable(self.take())
            self.take(")")
            self.take(";")
            if name not in self.env.values:
                raise Unsupported(f"undefined variable {name}")
            self.env.values[name] = number(self.env.values[name]) + 1
        elif self.accept("for"):
            name = self.variable(self.take())
            self.take(":=")
            first = integer(self.expr())
            self.take("to")
            last = integer(self.expr())
            self.take("do")
            start = self.i
            if last < first:
                self.body(False)
            for i in range(first, last+1):
                self.env.consume()
                self.i = start
                self.env.values[name] = float(i)
                self.body(True)
        else:
            name = self.variable(self.take())
            self.take(":=")
            self.env.values[name] = self.expr()
            self.take(";")


class Environment:
    def __init__(self, include=None):
        self.values = {"pi": math.pi}
        self.include = include
        self.remaining = 10000

    def consume(self):
        self.remaining -= 1
        if self.remaining < 0:
            raise Unsupported("declaration budget exceeded")

    def script(self, text):
        parser = Parser(text, self)
        while parser.peek():
            parser.statement()

    def value(self, text):
        parser = Parser(text, self)
        value = parser.expr()
        if parser.peek():
            raise Unsupported(f"unexpected token {parser.peek()!r}")
        return value

    def scalar(self, text):
        return number(self.value(text))

    def array(self, name):
        name = name.strip().lower()
        result = []
        while f"{name}[{len(result)}]" in self.values:
            result.append(number(self.values[f"{name}[{len(result)}]"]))
        return result
