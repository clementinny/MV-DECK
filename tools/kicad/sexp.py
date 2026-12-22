"""Minimal reader and writer for KiCad's s-expressions."""


class Q(str):
    """A quoted string. Plain str is a bare token."""


def parse(text):
    stack, i, n = [[]], 0, len(text)
    while i < n:
        c = text[i]
        if c in " \t\r\n":
            i += 1
        elif c == "(":
            stack.append([])
            i += 1
        elif c == ")":
            done = stack.pop()
            stack[-1].append(done)
            i += 1
        elif c == '"':
            j, out = i + 1, []
            while text[j] != '"':
                if text[j] == "\\":
                    j += 1
                    out.append({"n": "\n", "t": "\t"}.get(text[j], text[j]))
                else:
                    out.append(text[j])
                j += 1
            stack[-1].append(Q("".join(out)))
            i = j + 1
        else:
            j = i
            while text[j] not in " \t\r\n()\"":
                j += 1
            stack[-1].append(text[i:j])
            i = j
    return stack[0][0]


def atom(x):
    if isinstance(x, Q):
        return '"' + x.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'
    if isinstance(x, float):
        text = f"{x:.4f}".rstrip("0").rstrip(".")
        return "0" if text == "-0" else text
    return str(x)


def dump(node, depth=0):
    pad = "\t" * depth
    if not isinstance(node, list):
        return pad + atom(node)
    if not any(isinstance(x, list) for x in node):
        return pad + "(" + " ".join(atom(x) for x in node) + ")"
    head = []
    rest = list(node)
    while rest and not isinstance(rest[0], list):
        head.append(atom(rest.pop(0)))
    body = "\n".join(dump(x, depth + 1) for x in rest)
    return f"{pad}({' '.join(head)}\n{body}\n{pad})"


def find(node, key):
    return next((x for x in node if isinstance(x, list) and x and x[0] == key), None)


def find_all(node, key):
    return [x for x in node if isinstance(x, list) and x and x[0] == key]
