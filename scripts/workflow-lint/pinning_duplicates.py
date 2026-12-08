"""Duplicate-key scanner of the supply-chain gate (#452).

GitHub Actions and Compose reject a mapping that repeats a key, but PyYAML keeps both, so a later
duplicate `image:` would escape the other scanners. Unparsable files are reported by them, not here.
"""

import yaml
from pinning_files import (
    action_files,
    compose_files,
    finding,
    read_lines,
    workflow_files,
)
from pinning_merge import MERGE


def key_name(key):
    """The comparable name of an explicit scalar key (the merge key included), else None."""
    if not isinstance(key, yaml.ScalarNode):
        return None
    return MERGE if key.tag == MERGE else key.value


def mapping_duplicates(node):
    """Yields the key node of every explicit scalar key that repeats an earlier key of the mapping."""
    seen = set()
    for key, _ in node.value:
        name = key_name(key)
        if name is not None and name in seen:
            yield key
        seen.add(name)


def duplicates(node, visited):
    """Yields every repeated key node below `node`; aliases are followed once per node."""
    if id(node) in visited:
        return
    visited.add(id(node))
    if isinstance(node, yaml.MappingNode):
        yield from mapping_duplicates(node)
        children = [child for pair in node.value for child in pair]
    elif isinstance(node, yaml.SequenceNode):
        children = node.value
    else:
        return
    for child in children:
        yield from duplicates(child, visited)


def check_file(root, path):
    try:
        documents = list(yaml.compose_all("\n".join(read_lines(path))))
    except yaml.YAMLError:
        return 0
    errors = 0
    for document in documents:
        for key in duplicates(document, set()):
            message = f"duplicate key '{key_name(key)}' in one mapping, pinning cannot be verified"
            errors += finding(root, path, key.start_mark.line + 1, message)
    return errors


def check_duplicate_keys(root):
    paths = [*workflow_files(root), *action_files(root), *compose_files(root)]
    return sum(check_file(root, path) for path in paths)
