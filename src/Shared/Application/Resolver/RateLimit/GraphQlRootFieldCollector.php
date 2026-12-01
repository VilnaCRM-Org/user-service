<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use GraphQL\Language\AST\DocumentNode;
use GraphQL\Language\AST\FieldNode;
use GraphQL\Language\AST\FragmentDefinitionNode;
use GraphQL\Language\AST\FragmentSpreadNode;
use GraphQL\Language\AST\InlineFragmentNode;
use GraphQL\Language\AST\OperationDefinitionNode;
use GraphQL\Language\AST\SelectionNode;
use GraphQL\Language\AST\SelectionSetNode;

/**
 * Lists the root fields of an operation, following inline fragments and named
 * fragment spreads. The executor merges fields sharing a response name (alias, or
 * the field name) into one resolver call, so each response name is kept once, with
 * its first field; differently aliased fields stay separate because each executes.
 *
 * Fields under `@skip` or `@include(if: false)` are counted too: the collector can
 * only over-count those, never under-count.
 */
final readonly class GraphQlRootFieldCollector
{
    /**
     * @return list<FieldNode>
     */
    public function collect(DocumentNode $document, OperationDefinitionNode $operation): array
    {
        $fragments = [];
        foreach ($document->definitions as $definition) {
            if ($definition instanceof FragmentDefinitionNode) {
                $fragments[$definition->name->value] = $definition;
            }
        }
        $visited = [];

        $unique = [];
        foreach ($this->collectFields($operation->selectionSet, $fragments, $visited) as $field) {
            $unique[($field->alias ?? $field->name)->value] ??= $field;
        }

        return array_values($unique);
    }

    /**
     * @param array<string, FragmentDefinitionNode> $fragments
     * @param array<string, FragmentDefinitionNode> $visited
     *
     * @return list<FieldNode>
     */
    private function collectFields(
        SelectionSetNode $selectionSet,
        array $fragments,
        array &$visited
    ): array {
        $fields = [];
        foreach ($selectionSet->selections as $selection) {
            foreach ($this->fieldsOf($selection, $fragments, $visited) as $field) {
                $fields[] = $field;
            }
        }

        return $fields;
    }

    /**
     * @param array<string, FragmentDefinitionNode> $fragments
     * @param array<string, FragmentDefinitionNode> $visited
     *
     * @return list<FieldNode>
     */
    private function fieldsOf(SelectionNode $selection, array $fragments, array &$visited): array
    {
        return match (true) {
            $selection instanceof FieldNode => [$selection],
            $selection instanceof InlineFragmentNode => $this->collectFields(
                $selection->selectionSet,
                $fragments,
                $visited
            ),
            default => $this->fieldsOfSpread($selection, $fragments, $visited),
        };
    }

    /**
     * Each named fragment is expanded once, as the executor does, which also
     * keeps cyclic spreads from recursing forever.
     *
     * @param array<string, FragmentDefinitionNode> $fragments
     * @param array<string, FragmentDefinitionNode> $visited
     *
     * @return list<FieldNode>
     */
    private function fieldsOfSpread(
        FragmentSpreadNode $spread,
        array $fragments,
        array &$visited
    ): array {
        $name = $spread->name->value;
        $fragment = $fragments[$name] ?? null;
        if ($fragment === null || isset($visited[$name])) {
            return [];
        }
        $visited[$name] = $fragment;

        return $this->collectFields($fragment->selectionSet, $fragments, $visited);
    }
}
