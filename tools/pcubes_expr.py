"""Bounded interpreter for the Pascal-like script used by pCubes geometry."""
import math
import re


class Unsupported(ValueError):
    pass


def number(value):
    if isinstance(value, (str, bool)) or not math.isfinite(value):
        raise Unsupported("expected finite number")
    return float(value)


def integer(value):
    value = number(value)
    if not value.is_integer():
        raise Unsupported("expected integer")
    return int(value)


def _to_int(value):
    if isinstance(value, str):
        try:
            value = float(value.strip())
        except ValueError:
            raise Unsupported("expected number")
    if isinstance(value, bool):
        return int(value)
    if float(value).is_integer():
        return int(value)
    return int(round(value))


def _float_to_str(value):
    x = number(value)
    if x == 0.:
        return "0"
    text = f"{x:.15f}"
    if "e" in text or "E" in text:
        text = format(x, ".15g")
    if text.endswith("0"):
        text = text.rstrip("0")
    if text.endswith("."):
        text = text[:-1]
    if text in ("", "-"):
        return "0"
    return text


def _int_to_str(value):
    if isinstance(value, str):
        try:
            value = float(value.strip())
        except ValueError:
            raise Unsupported("invalid integer")
    text = _float_to_str(value)
    if "." in text:
        text = text.split(".", 1)[0]
    return text


def _concat(left, right):
    def part(v):
        if isinstance(v, str):
            return v
        if isinstance(v, bool):
            return "1" if v else "0"
        return _float_to_str(v)
    return part(left) + part(right)


def _hex_to_int(value):
    text = str(value)
    i = 0
    if text.startswith("$"):
        i = 1
    result = 0
    for ch in text[i:]:
        if "0" <= ch <= "9":
            digit = ord(ch) - ord("0")
        elif "a" <= ch <= "f":
            digit = ord(ch) - ord("a") + 10
        elif "A" <= ch <= "F":
            digit = ord(ch) - ord("A") + 10
        else:
            break
        result = ((result << 4) | digit) & 0xFFFFFFFF
    if result >= 0x80000000:
        result -= 0x100000000
    return result


def _to_int_string(value):
    if isinstance(value, str):
        text = value.strip()
        if text.startswith("$"):
            return _hex_to_int(text)
        try:
            return int(text, 10)
        except ValueError:
            raise Unsupported("invalid integer")
    return _to_int(value)


def _to_float_string(value):
    if isinstance(value, str):
        try:
            return float(value.strip())
        except ValueError:
            raise Unsupported("invalid float")
    return number(value)


KEYWORDS = {
    "and", "or", "xor", "not", "div", "mod", "shl", "shr",
    "if", "then", "else", "for", "to", "downto", "do",
    "while", "repeat", "until", "begin", "end", "case", "of",
    "procedure", "function", "include", "break", "continue", "exit",
    "true", "false",
}

ZERO_ARG_BUILTINS = {"random", "gettickcount", "now", "date", "time"}

BUILTINS = {
    "abs", "int", "frac", "round", "ceil", "floor", "trunc",
    "sin", "cos", "tan", "arcsin", "arccos", "arctan", "arctan2",
    "exp", "ln", "intpower", "sqr", "sqrt", "min", "max", "random",
    "inc", "dec", "val", "inttostr", "strtoint", "floattostr", "strtofloat",
    "hextoint", "copy", "pos", "length", "insert", "delete",
    "trim", "trimleft", "trimright", "uppercase", "lowercase", "format",
    "showmessage", "log", "getvar", "setvar", "varexists", "varremove",
    "now", "date", "time", "gettickcount", "requestnumbers", "callglobal",
    "datetostr", "strtodate", "timetostr", "strtotime", "formatdatetime",
    "dayofweek", "incmonth", "decodedate", "decodetime", "encodedate", "encodetime",
}


def unescape_expression(text):
    # pCubes XML attributes encode a quoted semicolon sequence as '';...''.
    return re.sub(r"'';([^']*)''", lambda m: "';" + m.group(1) + "'", text)


def has_statement_semicolon(text):
    quote = None
    for ch in text:
        if quote:
            if ch == quote:
                quote = None
            continue
        if ch in "'\"":
            quote = ch
        elif ch == ";":
            return True
    return False


def tokenize(text):
    tokens = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch.isspace():
            i += 1
            continue
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if ch == "{":
            j = text.find("}", i + 1)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("(*", i):
            j = text.find("*)", i + 2)
            i = n if j < 0 else j + 2
            continue
        if ch == "'":
            j = text.find("'", i + 1)
            if j < 0:
                raise Unsupported("unterminated string")
            tokens.append(("str", text[i + 1:j]))
            i = j + 1
            continue
        if ch.isdigit() or (ch == "." and i + 1 < n and text[i + 1].isdigit()):
            j = i
            while j < n and text[j].isdigit():
                j += 1
            if j < n and text[j] == "." and not (j + 1 < n and text[j + 1] == "."):
                j += 1
                while j < n and text[j].isdigit():
                    j += 1
            if j < n and text[j] in "eE" and j + 1 < n and (
                    text[j + 1].isdigit() or
                    (text[j + 1] in "+-" and j + 2 < n and text[j + 2].isdigit())):
                j += 1
                if text[j] in "+-":
                    j += 1
                while j < n and text[j].isdigit():
                    j += 1
            tokens.append(("num", text[i:j]))
            i = j
            continue
        if ch.isalpha() or ch == "_":
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            word = text[i:j].lower()
            tokens.append(("kw" if word in KEYWORDS else "ident", word))
            i = j
            continue
        two = text[i:i + 2]
        if two in (":=", "<>", "<=", ">=", ".."):
            tokens.append(("op", two))
            i += 2
            continue
        if ch in "+-*/^()[],;:=<>":
            tokens.append(("op", ch))
            i += 1
            continue
        raise Unsupported(f"unexpected character {ch!r}")
    return tokens


class Parser:
    def __init__(self, env, text):
        self.env = env
        self.tokens = tokenize(text)
        self.i = 0

    def peek(self):
        return self.tokens[self.i] if self.i < len(self.tokens) else (None, None)

    def text(self):
        return self.peek()[1]

    def kind(self):
        return self.peek()[0]

    def take(self, expected=None):
        token = self.peek()
        if token[0] is None:
            raise Unsupported(f"expected {expected or 'expression'}, got <end>")
        if expected is not None and token[1] != expected:
            raise Unsupported(f"expected {expected}, got {token[1]!r}")
        self.i += 1
        return token

    def accept(self, value):
        if self.peek()[1] == value:
            self.i += 1
            return True
        return False

    def expect_ident(self):
        kind, value = self.take()
        if kind != "ident":
            raise Unsupported(f"expected identifier, got {value!r}")
        return value

    def parse_program(self, stops=()):
        stmts = []
        while True:
            while self.accept(";"):
                pass
            kind, value = self.peek()
            if kind is None or value in stops:
                break
            if kind == "kw" and value in ("procedure", "function"):
                self.parse_definition()
                continue
            stmt = self.parse_statement()
            if stmt is not None:
                stmts.append(stmt)
            if self.peek()[1] == ";":
                self.i += 1
            elif self.peek()[1] == ")":
                # Some shipped puzzles contain an unmatched closing parenthesis.
                self.i += 1
            elif self.peek()[0] is not None and self.peek()[1] not in stops:
                # A statement can end without a semicolon before block end only.
                raise Unsupported(f"expected ;, got {self.peek()[1]!r}")
        return stmts

    def parse_definition(self):
        kind, _ = self.take()
        is_func = _ == "function"
        name = self.expect_ident()
        params = []
        if self.accept("("):
            while not self.accept(")"):
                if self.peek()[1] == "var":
                    self.accept("var")
                params.append(self.expect_ident())
                if not self.accept(","):
                    self.take(")")
                    break
        if self.accept(":"):
            while self.peek()[1] not in (";", None):
                self.take()
        self.accept(";")
        body = self.parse_statement()
        self.env.procs[name] = (params, is_func, body)

    def parse_statement(self):
        kind, value = self.peek()
        if kind is None:
            raise Unsupported("expected statement")
        if kind == "kw":
            if value == "begin":
                self.take()
                stmts = self.parse_program(("end",))
                self.take("end")
                return ("block", stmts)
            if value == "if":
                self.take()
                cond = self.parse_expr()
                self.take("then")
                then = self.parse_statement()
                other = None
                if self.peek()[1] == "else":
                    self.take()
                    other = self.parse_statement()
                return ("if", cond, then, other)
            if value == "for":
                self.take()
                var = self.expect_ident()
                self.take(":=")
                start = self.parse_expr()
                direction = self.take()[1]
                if direction not in ("to", "downto"):
                    raise Unsupported("expected to or downto")
                end = self.parse_expr()
                self.take("do")
                body = self.parse_statement()
                return ("for", var, start, direction == "to", end, body)
            if value == "while":
                self.take()
                cond = self.parse_expr()
                self.take("do")
                body = self.parse_statement()
                return ("while", cond, body)
            if value == "repeat":
                self.take()
                stmts = self.parse_program(("until",))
                self.take("until")
                cond = self.parse_expr()
                return ("repeat", stmts, cond)
            if value == "case":
                self.take()
                expr = self.parse_expr()
                self.take("of")
                branches = []
                other = None
                while True:
                    while self.accept(";"):
                        pass
                    if self.peek()[1] == "end":
                        self.take()
                        break
                    if self.peek()[0] is None:
                        raise Unsupported("expected end in case")
                    if self.peek()[1] == "else":
                        self.take()
                        other = self.parse_statement()
                        if self.accept(";"):
                            pass
                        continue
                    labels = []
                    while True:
                        first = self.parse_expr()
                        if self.accept(".."):
                            labels.append(("range", first, self.parse_expr()))
                        else:
                            labels.append(("value", first))
                        if not self.accept(","):
                            break
                    self.take(":")
                    if self.peek()[1] == ";":
                        stmt = ("empty",)
                    else:
                        stmt = self.parse_statement()
                    branches.append((labels, stmt))
                    self.accept(";")
                return ("case", expr, branches, other)
            if value in ("break", "continue", "exit"):
                self.take()
                return (value,)
            if value == "include":
                self.take()
                path = self.take()
                if path[0] != "str":
                    raise Unsupported("invalid include path")
                return ("include", path[1])
        # Assignment or call statement.
        if kind == "ident":
            start = self.i
            try:
                target = self.parse_lvalue()
                if self.peek()[1] == ":=":
                    self.take()
                    value_expr = self.parse_expr()
                    return ("assign", target, value_expr)
            except Unsupported:
                pass
            self.i = start
        expr = self.parse_expr()
        return ("call", expr)

    def parse_lvalue(self):
        name = self.expect_ident()
        indices = self.parse_indices()
        return ("var", name, indices)

    def parse_indices(self):
        indices = []
        if self.accept("["):
            if self.accept("]"):
                raise Unsupported("empty index")
            while True:
                indices.append(self.parse_expr())
                if self.accept(","):
                    continue
                self.take("]")
                break
        return indices

    def parse_expr(self):
        return self.parse_or()

    def parse_or(self):
        left = self.parse_and()
        while self.peek()[1] in ("or", "xor"):
            op = self.take()[1]
            right = self.parse_and()
            left = ("bin", op, left, right)
        return left

    def parse_and(self):
        left = self.parse_cmp()
        while self.peek()[1] == "and":
            op = self.take()[1]
            right = self.parse_cmp()
            left = ("bin", op, left, right)
        return left

    def parse_cmp(self):
        left = self.parse_add()
        while self.peek()[1] in ("=", "<>", "<", ">", "<=", ">="):
            op = self.take()[1]
            right = self.parse_add()
            left = ("bin", op, left, right)
        return left

    def parse_add(self):
        left = self.parse_unary()
        while self.peek()[1] in ("+", "-"):
            op = self.take()[1]
            right = self.parse_unary()
            left = ("bin", op, left, right)
        return left

    def parse_unary(self):
        kind, value = self.peek()
        if (kind == "op" and value in ("+", "-")) or value == "not":
            self.take()
            return ("un", value, self.parse_mul())
        return self.parse_mul()

    def parse_mul(self):
        left = self.parse_pow()
        while self.peek()[1] in ("*", "/", "div", "mod"):
            op = self.take()[1]
            right = self.parse_pow()
            left = ("bin", op, left, right)
        return left

    def parse_pow(self):
        left = self.parse_atom()
        while self.peek()[1] in ("^", "shl", "shr"):
            op = self.take()[1]
            right = self.parse_atom()
            left = ("bin", op, left, right)
        return left

    def parse_args(self):
        args = []
        if not self.accept("("):
            return args
        if self.accept(")"):
            return args
        while True:
            args.append(self.parse_expr())
            if self.accept(","):
                continue
            self.take(")")
            break
        return args

    def parse_atom(self):
        kind, value = self.peek()
        if kind is None:
            raise Unsupported("expected expression, got ''")
        if kind == "op" and value == "(":
            self.take()
            inner = self.parse_expr()
            self.take(")")
            return inner
        if kind == "num":
            self.take()
            if "." not in value and "e" not in value.lower():
                try:
                    n = int(value)
                    if -2147483647 <= n <= 2147483647:
                        return ("num", n)
                except ValueError:
                    pass
            return ("num", float(value))
        if kind == "str":
            self.take()
            return ("str", value)
        if kind == "kw" and value in ("true", "false"):
            self.take()
            return ("bool", value == "true")
        if kind == "ident":
            self.take()
            if self.peek()[1] == "(" or value in ZERO_ARG_BUILTINS:
                args = self.parse_args()
                return ("call", value, args)
            if self.peek()[1] == "[":
                indices = self.parse_indices()
                return ("var", value, indices)
            if value not in self.env.values and (value in self.env.procs or value in BUILTINS):
                return ("call", value, [])
            indices = self.parse_indices()
            return ("var", value, indices)
        raise Unsupported(f"unexpected token {value!r}")


def _key(name, indices):
    if not indices:
        return name
    return name + "[" + ",".join(str(_to_int(i)) for i in indices) + "]"


def _same(kind, a, b):
    if kind == "=":
        return a == b
    if kind == "<>":
        return a != b
    if kind == "<":
        return a < b
    if kind == ">":
        return a > b
    if kind == "<=":
        return a <= b
    if kind == ">=":
        return a >= b
    raise Unsupported(f"unknown operator {kind}")


def _truthy(value):
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        raise Unsupported("invalid condition type")
    return value != 0


class Environment:
    def __init__(self, include=None):
        self.values = {"pi": math.pi}
        self.include = include
        self.procs = {}
        self.remaining = 600000
        self.rng = 1

    def consume(self):
        self.remaining -= 1
        if self.remaining < 0:
            raise Unsupported("declaration budget exceeded")

    def script(self, text):
        parser = Parser(self, text)
        program = parser.parse_program()
        for stmt in program:
            if stmt[0] == "include":
                self.script(self.file(stmt[1]))
                continue
            flow = self.exec(stmt)
            if flow == "exit":
                break

    def file(self, path):
        if self.include is None:
            raise Unsupported("no include directory")
        return self.include(path)

    def value(self, text):
        text = unescape_expression(text)
        if not text.strip():
            # CalcExpression returns its default (zero) for an empty expression.
            return 0.
        if has_statement_semicolon(text):
            # CalcExpression runs "Result := <text>" as a script statement list.
            sentinel = object()
            saved = self.values.get("__calc_result", sentinel)
            self.values["__calc_result"] = 0.
            try:
                parser = Parser(self, "__calc_result := " + text)
                for stmt in parser.parse_program():
                    try:
                        self.exec(stmt)
                    except Unsupported:
                        break
                return self.values.get("__calc_result", 0.)
            finally:
                if saved is sentinel:
                    self.values.pop("__calc_result", None)
                else:
                    self.values["__calc_result"] = saved
        parser = Parser(self, text)
        expr = parser.parse_expr()
        while parser.peek()[1] == ")":
            parser.take()
        if parser.peek()[0] is not None:
            raise Unsupported(f"unexpected token {parser.peek()[1]!r}")
        return self.eval(expr)

    def scalar(self, text):
        return number(self.value(text))

    def array(self, name):
        name = name.strip().lower()
        result = []
        while f"{name}[{len(result)}]" in self.values:
            result.append(number(self.values[f"{name}[{len(result)}]"]))
        return result

    def read_var(self, name, indices):
        key = _key(name, indices)
        if key in self.values:
            return self.values[key]
        if len(indices) == 1 and name in self.values and isinstance(self.values[name], str):
            text = self.values[name]
            i = _to_int(indices[0])
            if 1 <= i <= len(text):
                return text[i - 1]
        raise Unsupported(f"undefined variable {key}")

    def write_var(self, name, indices, value):
        key = _key(name, indices)
        if key not in self.values and len(indices) == 1 and name in self.values \
                and isinstance(self.values[name], str):
            text = self.values[name]
            i = _to_int(indices[0])
            if not 1 <= i <= len(text):
                raise Unsupported("string index out of range")
            self.values[name] = text[:i - 1] + str(value)[:1] + text[i:]
            return
        self.values[key] = value

    def run_block(self, stmts):
        for stmt in stmts:
            if stmt[0] == "include":
                parser = Parser(self, self.file(stmt[1]))
                flow = self.run_block(parser.parse_program())
            else:
                flow = self.exec(stmt)
            if flow is not None:
                return flow
        return None

    def exec(self, stmt):
        self.consume()
        kind = stmt[0]
        if kind == "empty":
            return None
        if kind == "block":
            return self.run_block(stmt[1])
        if kind == "assign":
            value = self.eval(stmt[2])
            name, indices = stmt[1][1], [self.eval(i) for i in stmt[1][2]]
            self.write_var(name, indices, value)
            return None
        if kind == "call":
            self.eval(stmt[1])
            return None
        if kind == "if":
            if _truthy(self.eval(stmt[1])):
                return self.exec(stmt[2])
            if stmt[3] is not None:
                return self.exec(stmt[3])
            return None
        if kind == "for":
            _, var, start, inc, end, body = stmt
            first = _to_int(self.eval(start))
            last = _to_int(self.eval(end))
            step = 1 if inc else -1
            i = first
            while (i <= last) if inc else (i >= last):
                self.consume()
                self.values[var] = i
                flow = self.exec(body)
                if flow == "break":
                    return None
                if flow == "exit":
                    return flow
                i += step
            return None
        if kind == "while":
            while _truthy(self.eval(stmt[1])):
                self.consume()
                flow = self.exec(stmt[2])
                if flow == "break":
                    return None
                if flow == "exit":
                    return flow
            return None
        if kind == "repeat":
            while True:
                self.consume()
                flow = self.run_block(stmt[1])
                if flow == "break":
                    return None
                if flow == "exit":
                    return flow
                if _truthy(self.eval(stmt[2])):
                    return None
        if kind == "case":
            selector = self.eval(stmt[1])
            for labels, branch in stmt[2]:
                for label in labels:
                    if label[0] == "range":
                        low = self.eval(label[1])
                        high = self.eval(label[2])
                        if low > high:
                            low, high = high, low
                        match = low <= selector <= high
                    else:
                        match = selector == self.eval(label[1])
                    if match:
                        return self.exec(branch)
            if stmt[3] is not None:
                return self.exec(stmt[3])
            return None
        if kind in ("break", "continue", "exit"):
            return kind if kind != "continue" else None
        raise Unsupported(f"unsupported statement {kind}")

    def eval(self, expr):
        self.consume()
        kind = expr[0]
        if kind in ("num", "str", "bool"):
            return expr[1]
        if kind == "var":
            indices = [self.eval(index) for index in expr[2]]
            return self.read_var(expr[1], indices)
        if kind == "un":
            op = expr[1]
            value = self.eval(expr[2])
            if op == "+":
                return number(value)
            if op == "-":
                return -number(value) if not isinstance(value, str) else _raise("invalid unary")
            if op == "not":
                if isinstance(value, bool):
                    return not value
                if isinstance(value, str):
                    raise Unsupported("invalid unary not")
                return ~_to_int(value)
        if kind == "bin":
            op = expr[1]
            left = self.eval(expr[2])
            right = self.eval(expr[3])
            return self.binary(op, left, right)
        if kind == "call":
            return self.call(expr[1], expr[2])
        raise Unsupported(f"unsupported expression {kind}")

    def binary(self, op, left, right):
        try:
            if op == "+":
                if isinstance(left, str) or isinstance(right, str):
                    return _concat(left, right)
                return left + right
            if op == "-":
                return number(left) - number(right)
            if op == "*":
                return number(left) * number(right)
            if op == "/":
                return number(left) / number(right)
            if op == "div":
                return math.trunc(_to_int(left) / _to_int(right))
            if op == "mod":
                a, b = _to_int(left), _to_int(right)
                return int(math.fmod(a, b))
            if op == "^":
                return math.pow(number(left), number(right))
            if op in ("shl", "shr"):
                a, b = _to_int(left), _to_int(right)
                return a << b if op == "shl" else a >> b
            if op in ("and", "or", "xor"):
                if isinstance(left, bool) and isinstance(right, bool):
                    return (left and right) if op == "and" else (
                        (left or right) if op == "or" else (left != right))
                a, b = _to_int(left), _to_int(right)
                return (a & b) if op == "and" else ((a | b) if op == "or" else (a ^ b))
            if op in ("=", "<>", "<", ">", "<=", ">="):
                if isinstance(left, str) or isinstance(right, str):
                    if not (isinstance(left, str) and isinstance(right, str)):
                        if op == "=":
                            return False
                        if op == "<>":
                            return True
                        raise Unsupported("invalid comparison")
                    return _same(op, left, right)
                if isinstance(left, bool) or isinstance(right, bool):
                    left, right = _to_int(left), _to_int(right)
                return _same(op, number(left), number(right))
        except (ZeroDivisionError, ValueError, OverflowError) as error:
            raise Unsupported(str(error))
        raise Unsupported(f"unknown operator {op}")

    def call(self, name, args):
        if name in self.procs:
            params, is_func, body = self.procs[name]
            values = [self.eval(arg) for arg in args]
            if len(values) != len(params):
                raise Unsupported(f"wrong parameters amount for {name}")
            for param, value in zip(params, values):
                self.values[param] = value
            if body[0] == "block":
                flow = self.run_block(body[1])
            else:
                flow = self.exec(body)
            if flow == "exit":
                pass
            if is_func:
                if "result" not in self.values:
                    raise Unsupported(f"function {name} returned no result")
                return self.values["result"]
            return 0
        if name not in BUILTINS:
            raise Unsupported(f"unknown function {name}")
        return self.builtin(name, args)

    def _lvalue(self, arg):
        if arg[0] != "var":
            raise Unsupported("expected variable")
        indices = [self.eval(index) for index in arg[2]]
        return arg[1], indices

    def builtin(self, name, args):
        def values():
            return [self.eval(arg) for arg in args]

        def one():
            if len(args) != 1:
                raise Unsupported(f"invalid argument count for {name}")
            return self.eval(args[0])

        if name == "inc":
            if not 1 <= len(args) <= 2:
                raise Unsupported("invalid argument count for inc")
            key = self._lvalue(args[0])
            delta = self.eval(args[1]) if len(args) == 2 else 1
            current = self.read_var(*key)
            result = number(current) + number(delta)
            self.write_var(*key, result)
            return result
        if name == "dec":
            if not 1 <= len(args) <= 2:
                raise Unsupported("invalid argument count for dec")
            key = self._lvalue(args[0])
            delta = self.eval(args[1]) if len(args) == 2 else 1
            current = self.read_var(*key)
            result = number(current) - number(delta)
            self.write_var(*key, result)
            return result
        if name == "delete":
            if len(args) != 3:
                raise Unsupported("invalid argument count for delete")
            key = self._lvalue(args[0])
            pos = _to_int(self.eval(args[1]))
            count = _to_int(self.eval(args[2]))
            text = str(self.read_var(*key))
            if 1 <= pos <= len(text) and count > 0:
                text = text[:pos - 1] + text[pos - 1 + count:]
            self.write_var(*key, text)
            return text
        if name == "insert":
            if len(args) != 3:
                raise Unsupported("invalid argument count for insert")
            text = str(self.eval(args[0]))
            key = self._lvalue(args[1])
            pos = _to_int(self.eval(args[2]))
            target = str(self.read_var(*key))
            pos = max(1, min(len(target) + 1, pos))
            target = target[:pos - 1] + text + target[pos - 1:]
            self.write_var(*key, target)
            return target
        if name == "val":
            if len(args) != 3:
                raise Unsupported("invalid argument count for val")
            text = str(self.eval(args[0])).lstrip()
            key_num = self._lvalue(args[1])
            key_code = self._lvalue(args[2])
            match = re.match(r"[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?", text)
            if not match:
                self.write_var(*key_num, 0.)
                self.write_var(*key_code, 1 if text else 0)
                return True
            self.write_var(*key_num, float(match.group(0)))
            self.write_var(*key_code, 0 if match.end() == len(text) else match.end() + 1)
            return True

        if name == "random":
            if len(args) == 0:
                self.rng = (self.rng * 1103515245 + 12345) & 0x7fffffff
                return self.rng / 2147483648.0
            if len(args) == 1:
                limit = round(number(self.eval(args[0])))
                if limit <= 0:
                    return 0
                self.rng = (self.rng * 1103515245 + 12345) & 0x7fffffff
                return int((self.rng / 2147483648.0) * limit)
            raise Unsupported("invalid argument count for random")

        if name == "inttostr":
            return _int_to_str(one())
        if name == "floattostr":
            return _float_to_str(one())
        if name == "strtoint":
            return _to_int_string(one())
        if name == "strtofloat":
            return _to_float_string(one())
        if name == "hextoint":
            return _hex_to_int(one())
        if name == "copy":
            if len(args) != 3:
                raise Unsupported("invalid argument count for copy")
            text = str(self.eval(args[0]))
            start = _to_int(self.eval(args[1]))
            count = _to_int(self.eval(args[2]))
            if count <= 0:
                return ""
            if start < 1:
                count += start - 1
                start = 1
            return text[start - 1:start - 1 + count] if count > 0 else ""
        if name == "pos":
            if len(args) != 2:
                raise Unsupported("invalid argument count for pos")
            sub = str(self.eval(args[0]))
            text = str(self.eval(args[1]))
            return text.find(sub) + 1
        if name == "length":
            return len(str(one()))
        if name == "trim":
            return str(one()).strip()
        if name == "trimleft":
            return str(one()).lstrip()
        if name == "trimright":
            return str(one()).rstrip()
        if name == "uppercase":
            return str(one()).upper()
        if name == "lowercase":
            return str(one()).lower()
        if name == "format":
            if len(args) < 2:
                raise Unsupported("invalid argument count for format")
            fmt = str(self.eval(args[0]))
            vals = [self.eval(arg) for arg in args[1:]]
            out = []
            k = 0
            i = 0
            while i < len(fmt):
                if fmt[i] != "%":
                    out.append(fmt[i])
                    i += 1
                    continue
                j = i + 1
                while j < len(fmt) and fmt[j] not in "dsfFxgGeEuU":
                    j += 1
                if j >= len(fmt):
                    out.append(fmt[i:])
                    break
                spec = fmt[i:j + 1]
                v = vals[k] if k < len(vals) else 0
                k += 1
                try:
                    out.append(spec % (v if spec[-1] in "s" else (float(v) if isinstance(v, (int, float, bool)) else v)))
                except (TypeError, ValueError):
                    out.append(str(v))
                i = j + 1
            return "".join(out)
        if name == "showmessage" or name == "log":
            values()
            return True
        if name == "requestnumbers":
            return False
        if name == "getvar":
            key = str(one()).strip().lower()
            if key in self.values:
                return self.values[key]
            raise Unsupported("undefined variable")
        if name == "setvar":
            if len(args) != 2:
                raise Unsupported("invalid argument count for setvar")
            key = str(self.eval(args[0])).strip().lower()
            if not re.fullmatch(r"[a-z_]\w*", key):
                raise Unsupported("invalid variable name")
            self.values[key] = self.eval(args[1])
            return True
        if name == "varexists":
            key = str(one()).strip().lower()
            return key in self.values
        if name == "varremove":
            key = str(one()).strip().lower()
            self.values.pop(key, None)
            return True
        if name == "callglobal":
            # pCubes only supplies CallGlobal callbacks through optional puzzle
            # classes. The public source has no callback, so texture and
            # tenon/groove helpers have no effect on geometry or legality.
            if not args:
                raise Unsupported("CallGlobal needs a function name")
            fn = str(self.eval(args[0])).strip().lower()
            for arg in args[1:]:
                self.eval(arg)
            if fn in ("getvisiblepartcontaining", "findfacebynorm"):
                return -1
            if fn in ("gettexture", "getcolor"):
                return ""
            if fn in ("settexture", "settenon", "setgroove"):
                return True
            raise Unsupported(f"unsupported CallGlobal {fn}")
        if name in ("now", "date", "time", "gettickcount"):
            return 0
        if name in ("datetostr", "strtodate", "timetostr", "strtotime", "formatdatetime",
                    "dayofweek", "incmonth", "decodedate", "decodetime", "encodedate", "encodetime"):
            return 0

        vals = values()
        if name == "abs":
            return abs(number(vals[0])) if len(vals) == 1 else _raise("invalid argument count")
        if name == "int":
            x = number(vals[0])
            return math.trunc(x)
        if name == "frac":
            return math.modf(number(vals[0]))[0]
        if name == "round":
            return round(number(vals[0]))
        if name == "ceil":
            return math.ceil(number(vals[0]))
        if name == "floor":
            return math.floor(number(vals[0]))
        if name == "trunc":
            return math.trunc(number(vals[0]))
        if name == "sin":
            return math.sin(number(vals[0]))
        if name == "cos":
            return math.cos(number(vals[0]))
        if name == "tan":
            return math.tan(number(vals[0]))
        if name == "arcsin":
            return math.asin(max(-1., min(1., number(vals[0]))))
        if name == "arccos":
            return math.acos(max(-1., min(1., number(vals[0]))))
        if name == "arctan":
            return math.atan(number(vals[0]))
        if name == "arctan2":
            return math.atan2(number(vals[0]), number(vals[1]))
        if name == "exp":
            return math.exp(number(vals[0]))
        if name == "ln":
            x = number(vals[0])
            if x <= 0:
                raise Unsupported("invalid log argument")
            return math.log(x)
        if name == "intpower":
            return math.pow(number(vals[0]), round(number(vals[1])))
        if name == "sqr":
            x = number(vals[0])
            return x * x
        if name == "sqrt":
            x = number(vals[0])
            if x < 0:
                raise Unsupported("negative sqrt")
            return math.sqrt(x)
        if name == "min":
            return min(number(vals[0]), number(vals[1]))
        if name == "max":
            return max(number(vals[0]), number(vals[1]))
        raise Unsupported(f"unknown function {name}")


def _raise(message):
    raise Unsupported(message)
