"""Schema-aware node locators of the supply-chain gate (#452).

Each locator takes one YAML document (a node tree) and yields only the nodes that sit where
GitHub Actions or Compose reads them: `env: {uses: x}` or `labels: {image: y}` are never yielded.
"""

import yaml
from pinning_merge import effective_entries, entries, lookup


def values(node, name):
    """Yields every value stored under the scalar key `name` of a mapping."""
    for key, value in entries(node):
        if isinstance(key, yaml.ScalarNode) and key.value == name:
            yield value


def items(node):
    return node.value if isinstance(node, yaml.SequenceNode) else []


def jobs(document):
    for section in values(document, "jobs"):
        for _, job in entries(section):
            yield job


def step_values(holders, name):
    for holder in holders:
        for steps in values(holder, "steps"):
            for step in items(steps):
                yield from values(step, name)


def image_of(node):
    """The image of a container or service: the scalar itself, or the `image` of its mapping."""
    if isinstance(node, yaml.ScalarNode):
        return [node]
    image = lookup(node, "image")
    return [] if image is None else [image]


def workflow_uses(document):
    for job in jobs(document):
        yield from values(job, "uses")
    yield from step_values(jobs(document), "uses")


def action_uses(document):
    yield from step_values(values(document, "runs"), "uses")


def action_images(document):
    """The `runs.image` of a Docker container action (a `docker://` reference or a local path)."""
    for runs in values(document, "runs"):
        yield from values(runs, "image")


def all_scalars(document):
    """Yields every scalar node of a document, mapping keys and values and sequence items alike;
    a node reached twice (an alias, a merge key, a cycle) is yielded once."""
    seen, pending = set(), [document]
    while pending:
        node = pending.pop()
        if id(node) in seen:
            continue
        seen.add(id(node))
        if isinstance(node, yaml.ScalarNode):
            yield node
        elif isinstance(node, yaml.SequenceNode):
            pending.extend(reversed(node.value))
        elif isinstance(node, yaml.MappingNode):
            pending.extend(part for pair in reversed(node.value) for part in pair[::-1])


def workflow_runs(document):
    yield from step_values(jobs(document), "run")


def action_runs(document):
    yield from step_values(values(document, "runs"), "run")


def workflow_images(document):
    for job in jobs(document):
        for container in values(job, "container"):
            yield from image_of(container)
        for services in values(job, "services"):
            for _, service in effective_entries(services):
                yield from image_of(service)


def compose_images(document):
    for services in values(document, "services"):
        for _, service in effective_entries(services):
            image = lookup(service, "image")
            if image is not None:
                yield image
