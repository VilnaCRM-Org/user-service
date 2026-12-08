"""YAML merge-key (`<<`) resolution of the supply-chain gate (#452)."""

import yaml

MERGE = "tag:yaml.org,2002:merge"


def entries(node, seen=frozenset()):
    """Yields (key, value) of a mapping, `<<` merge keys expanded; nothing for any other node."""
    if not isinstance(node, yaml.MappingNode) or id(node) in seen:
        return
    seen = seen | {id(node)}
    for key, value in node.value:
        if isinstance(key, yaml.ScalarNode) and key.tag == MERGE:
            merged = value.value if isinstance(value, yaml.SequenceNode) else [value]
            for item in merged:
                yield from entries(item, seen)
        else:
            yield key, value


def lookup(node, name, seen=frozenset()):
    """The value stored under the scalar key `name` once merge keys resolve, or None: an explicit
    key beats a merged one and, within a merge sequence, an earlier source beats a later one.
    """
    if not isinstance(node, yaml.MappingNode) or id(node) in seen:
        return None
    seen, merged = seen | {id(node)}, []
    for key, value in node.value:
        if isinstance(key, yaml.ScalarNode) and key.tag == MERGE:
            merged += value.value if isinstance(value, yaml.SequenceNode) else [value]
        elif isinstance(key, yaml.ScalarNode) and key.value == name:
            return value
    found = (lookup(source, name, seen) for source in merged)
    return next((value for value in found if value is not None), None)


def effective_entries(node):
    """Yields (key, value) of a mapping as YAML merge keys resolve it: one entry per key name, an
    explicit key beating a merged one and an earlier merge source beating a later one.
    """
    seen = set()
    for key, value in ordered_entries(node):
        name = key.value if isinstance(key, yaml.ScalarNode) else id(key)
        if name not in seen:
            seen.add(name)
            yield key, value


def ordered_entries(node, seen=frozenset()):
    """Explicit entries first, then each merge source's entries in merge order."""
    if not isinstance(node, yaml.MappingNode) or id(node) in seen:
        return
    seen, merged = seen | {id(node)}, []
    for key, value in node.value:
        if isinstance(key, yaml.ScalarNode) and key.tag == MERGE:
            merged += value.value if isinstance(value, yaml.SequenceNode) else [value]
        else:
            yield key, value
    for source in merged:
        yield from ordered_entries(source, seen)
