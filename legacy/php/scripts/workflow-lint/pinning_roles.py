"""Scalar roles of the supply-chain gate (#452): which uses of a scalar are shell `run` text.

A YAML alias or merge key can make one node appear in several places. The walk follows every use
through a small state machine over the path (`jobs.<id>.steps[*].run` of a workflow,
`runs.steps[*].run` of an action), visiting each (node, state) pair once, so a scalar gets the
role of each place it is used and an alias cycle cannot loop.
"""

import yaml
from pinning_merge import MERGE

ANY = object()
WORKFLOW = {("root", "jobs"): "jobs", ("jobs", ANY): "job", ("job", "steps"): "steps"}
ACTION = {("root", "runs"): "runs", ("runs", "steps"): "steps"}
STEP = {("step", "run"): "run"}


def scalar_roles(document, table):
    """Maps id(scalar) to the set of its roles: "shell" for a use as `run` text, "value" for any
    other use, mapping keys included."""
    roles, seen, pending = {}, set(), [(document, "root")]
    while pending:
        node, state = pending.pop()
        if (id(node), state) in seen:
            continue
        seen.add((id(node), state))
        if isinstance(node, yaml.ScalarNode):
            roles.setdefault(id(node), set()).add(
                "shell" if state == "run" else "value"
            )
        elif isinstance(node, yaml.SequenceNode):
            item = "step" if state == "steps" else "other"
            pending.extend((child, item) for child in node.value)
        elif isinstance(node, yaml.MappingNode):
            pending.extend(mapping_children(node, state, {**table, **STEP}))
    return roles


def mapping_children(node, state, table):
    """The (child, state) pairs of a mapping; a `<<` value keeps the mapping's own state."""
    for key, value in node.value:
        if isinstance(key, yaml.ScalarNode) and key.tag == MERGE:
            sources = value.value if isinstance(value, yaml.SequenceNode) else [value]
            yield from ((source, state) for source in sources)
            continue
        yield key, "other"
        name = key.value if isinstance(key, yaml.ScalarNode) else None
        yield value, table.get((state, name), table.get((state, ANY), "other"))
