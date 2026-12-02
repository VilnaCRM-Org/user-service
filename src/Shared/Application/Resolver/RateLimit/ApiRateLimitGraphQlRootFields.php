<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use GraphQL\Language\AST\FieldNode;
use GraphQL\Language\AST\FragmentDefinitionNode;
use GraphQL\Language\AST\FragmentSpreadNode;
use GraphQL\Language\AST\InlineFragmentNode;
use GraphQL\Language\AST\OperationDefinitionNode;
use GraphQL\Language\AST\SelectionSetNode;

final readonly class ApiRateLimitGraphQlRootFields
{
    /**
     * @param array<string, FragmentDefinitionNode> $fragments
     */
    public function __construct(
        private OperationDefinitionNode $operation,
        private array $fragments,
    ) {
    }

    /**
     * @return list<FieldNode>
     */
    public function all(): array
    {
        $expandedFragmentNames = [];

        return $this->collectFromSelectionSet(
            $this->operation->selectionSet,
            $expandedFragmentNames
        );
    }

    /**
     * @param list<string> $fieldNames
     *
     * @return list<FieldNode>
     */
    public function matchingMutationFields(array $fieldNames): array
    {
        if ($this->operation->operation !== 'mutation') {
            return [];
        }

        $matchingFields = [];
        foreach ($this->all() as $field) {
            if (in_array($field->name->value, $fieldNames, true)) {
                $matchingFields[] = $field;
            }
        }

        return $matchingFields;
    }

    /**
     * @param array<string, true> $expandedFragmentNames
     *
     * @return list<FieldNode>
     */
    private function collectFromSelectionSet(
        SelectionSetNode $selectionSet,
        array &$expandedFragmentNames
    ): array {
        $fields = [];
        foreach ($selectionSet->selections as $selection) {
            array_push(
                $fields,
                ...$this->resolveSelectionFields($selection, $expandedFragmentNames)
            );
        }

        return $fields;
    }

    /**
     * @param array<string, true> $expandedFragmentNames
     *
     * @return list<FieldNode>
     */
    private function resolveSelectionFields(
        mixed $selection,
        array &$expandedFragmentNames
    ): array {
        if ($selection instanceof FieldNode) {
            return [$selection];
        }

        if ($selection instanceof InlineFragmentNode) {
            return $this->collectFromSelectionSet(
                $selection->selectionSet,
                $expandedFragmentNames
            );
        }

        return $selection instanceof FragmentSpreadNode
            ? $this->resolveFragmentFields($selection, $expandedFragmentNames)
            : [];
    }

    /**
     * @param array<string, true> $expandedFragmentNames
     *
     * @return list<FieldNode>
     */
    private function resolveFragmentFields(
        FragmentSpreadNode $selection,
        array &$expandedFragmentNames
    ): array {
        $fragmentName = $selection->name->value;
        if (($expandedFragmentNames[$fragmentName] ?? false) === true) {
            return [];
        }

        $fragment = $this->fragments[$fragmentName] ?? null;
        if (!$fragment instanceof FragmentDefinitionNode) {
            return [];
        }

        $expandedFragmentNames[$fragmentName] = true;

        return $this->collectFromSelectionSet($fragment->selectionSet, $expandedFragmentNames);
    }
}
