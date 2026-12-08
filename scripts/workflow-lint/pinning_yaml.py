"""YAML access of the supply-chain gate (#452): parses a file and judges the nodes a locator finds."""

import yaml
from pinning_files import finding, read_lines


def error_line(error):
    mark = getattr(error, "problem_mark", None) or getattr(error, "context_mark", None)
    return mark.line + 1 if mark else 1


def scan_yaml(root, path, locate, judge):
    """Reports every (line, message) that judge(node, lines) returns for a node that locate(document)
    yields; an unparsable file is a finding at the line where the parser stopped."""
    lines = read_lines(path)
    try:
        documents = list(yaml.compose_all("\n".join(lines)))
    except yaml.YAMLError as error:
        message = " ".join(str(error).split())
        return finding(
            root,
            path,
            error_line(error),
            f"invalid YAML, pinning cannot be verified: {message}",
        )
    errors = 0
    for document in documents:
        for node in locate(document):
            for number, problem in judge(node, lines):
                errors += finding(root, path, number, problem)
    return errors
