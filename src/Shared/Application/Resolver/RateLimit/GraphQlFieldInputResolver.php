<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use GraphQL\Language\AST\FieldNode;
use GraphQL\Language\AST\ListValueNode;
use GraphQL\Language\AST\ObjectValueNode;
use GraphQL\Language\AST\OperationDefinitionNode;
use GraphQL\Language\AST\StringValueNode;
use GraphQL\Language\AST\ValueNode;
use GraphQL\Language\AST\VariableNode;

/**
 * Resolves the `input` argument of a mutation field to a plain array, whether it
 * is written inline, passed through variables or left to a variable default.
 * Only string, object, list and variable values are needed to find the email or
 * pending session id; any other literal resolves to null.
 */
final readonly class GraphQlFieldInputResolver
{
    private const INPUT_ARGUMENT = 'input';

    /**
     * @param array<array-key, array|bool|float|int|string|null> $variables
     *
     * @return array<array-key, array|bool|float|int|string|null>
     */
    public function resolveInput(FieldNode $field, array $variables): array
    {
        foreach ($field->arguments as $argument) {
            if ($argument->name->value === self::INPUT_ARGUMENT) {
                $input = $this->resolveValue($argument->value, $variables);

                return is_array($input) ? $input : [];
            }
        }

        return [];
    }

    /**
     * Variables the client omitted fall back to the default value declared by
     * the operation, exactly like the executor does; an explicit null is kept.
     *
     * @param array<array-key, array|bool|float|int|string|null> $variables
     *
     * @return array<array-key, array|bool|float|int|string|null>
     */
    public function applyDefaults(OperationDefinitionNode $operation, array $variables): array
    {
        foreach ($operation->variableDefinitions as $definition) {
            $name = $definition->variable->name->value;
            if (!array_key_exists($name, $variables) && $definition->defaultValue !== null) {
                $variables[$name] = $this->resolveValue($definition->defaultValue, []);
            }
        }

        return $variables;
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $variables
     *
     * @return array<array-key, array|bool|float|int|string|null>|bool|float|int|string|null
     */
    private function resolveValue(
        ValueNode $node,
        array $variables
    ): array|bool|float|int|string|null {
        return match (true) {
            $node instanceof StringValueNode => $node->value,
            $node instanceof ObjectValueNode => $this->resolveObject($node, $variables),
            $node instanceof ListValueNode => $this->resolveList($node, $variables),
            $node instanceof VariableNode => $variables[$node->name->value] ?? null,
            default => null,
        };
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $variables
     *
     * @return array<string, array|bool|float|int|string|null>
     */
    private function resolveObject(ObjectValueNode $node, array $variables): array
    {
        $values = [];
        foreach ($node->fields as $field) {
            $values[$field->name->value] = $this->resolveValue($field->value, $variables);
        }

        return $values;
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $variables
     *
     * @return list<array|bool|float|int|string|null>
     */
    private function resolveList(ListValueNode $node, array $variables): array
    {
        $values = [];
        foreach ($node->values as $value) {
            $values[] = $this->resolveValue($value, $variables);
        }

        return $values;
    }
}
