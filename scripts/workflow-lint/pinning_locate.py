"""Schema-aware node locators of the supply-chain gate (#452).

Each locator takes one YAML document (a node tree) and yields only the nodes that sit where
GitHub Actions or Compose reads them: `env: {uses: x}` or `labels: {image: y}` are never yielded.
"""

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
    return [node] if isinstance(node, yaml.ScalarNode) else list(values(node, "image"))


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


def workflow_runs(document):
    yield from step_values(jobs(document), "run")


def action_runs(document):
    yield from step_values(values(document, "runs"), "run")


def workflow_images(document):
    for job in jobs(document):
        for container in values(job, "container"):
            yield from image_of(container)
        for services in values(job, "services"):
            for _, service in entries(services):
                yield from image_of(service)


def compose_images(document):
    for services in values(document, "services"):
        for _, service in entries(services):
            yield from values(service, "image")
