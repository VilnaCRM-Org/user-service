"""YAML access of the supply-chain gate (#452): finds every `uses:`/`image:`/`run:` key whatever its spelling."""

import yaml
from pinning_files import finding, read_lines


def pairs(documents, keys):
    """Yields (key, value node) for every mapping entry whose key is a scalar named in `keys`."""
    stack, seen = list(documents), set()
    while stack:
        node = stack.pop()
        if node is None or id(node) in seen:
            continue
        seen.add(id(node))
        if isinstance(node, yaml.MappingNode):
            for key, value in node.value:
                if isinstance(key, yaml.ScalarNode) and key.value in keys:
                    yield key.value, value
                stack.extend((key, value))
        elif isinstance(node, yaml.SequenceNode):
            stack.extend(node.value)


def scan_yaml(root, path, keys, judge):
    """Reports every (line, message) that judge(key, node, lines) returns; an unparsable file is a finding."""
    lines = read_lines(path)
    try:
        documents = list(yaml.compose_all("\n".join(lines)))
    except yaml.YAMLError as error:
        message = " ".join(str(error).split())
        return finding(
            root, path, 1, f"invalid YAML, pinning cannot be verified: {message}"
        )
    errors = 0
    for key, node in pairs(documents, keys):
        for number, problem in judge(key, node, lines):
            errors += finding(root, path, number, problem)
    return errors
