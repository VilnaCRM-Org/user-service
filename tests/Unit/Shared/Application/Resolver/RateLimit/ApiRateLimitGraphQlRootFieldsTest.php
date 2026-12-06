<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlRootFields;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Language\AST\FieldNode;
use GraphQL\Language\AST\FragmentDefinitionNode;
use GraphQL\Language\AST\OperationDefinitionNode;
use GraphQL\Language\Parser;

final class ApiRateLimitGraphQlRootFieldsTest extends UnitTestCase
{
    public function testRepeatedFragmentSpreadIsExpandedOnce(): void
    {
        $rootFields = $this->rootFields(
            'mutation { ...F ...F } fragment F on Mutation { signIn { id } }'
        );

        self::assertSame(['signIn'], $this->fieldNames($rootFields->all()));
    }

    public function testCyclicFragmentsTerminate(): void
    {
        $rootFields = $this->rootFields(
            'mutation { ...A } fragment A on Mutation { a ...B } fragment B on Mutation { b ...A }'
        );

        self::assertSame(['a', 'b'], $this->fieldNames($rootFields->all()));
    }

    public function testDeeplyRepeatedFragmentsDoNotExpandExponentially(): void
    {
        $depth = 40;
        $document = 'mutation { ...F0 }';
        for ($level = 0; $level < $depth; ++$level) {
            $document .= sprintf(
                ' fragment F%d on Mutation { ...F%d ...F%d }',
                $level,
                $level + 1,
                $level + 1
            );
        }
        $document .= sprintf(' fragment F%d on Mutation { leaf }', $depth);

        $fields = $this->rootFields($document)->all();

        self::assertSame(['leaf'], $this->fieldNames($fields));
    }

    public function testFieldsKeepDocumentOrderAcrossInlineAndNamedFragments(): void
    {
        $rootFields = $this->rootFields(
            implode(' ', [
                'mutation { first ... on Mutation { second } ...F last }',
                'fragment F on Mutation { third }',
            ])
        );

        self::assertSame(
            ['first', 'second', 'third', 'last'],
            $this->fieldNames($rootFields->all())
        );
    }

    public function testMatchingMutationFieldsUseTheExpandedFields(): void
    {
        $rootFields = $this->rootFields(
            'mutation { ...F ...F other } fragment F on Mutation { signIn }'
        );

        self::assertSame(
            ['signIn'],
            $this->fieldNames($rootFields->matchingMutationFields(['signIn']))
        );
    }

    private function rootFields(string $source): ApiRateLimitGraphQlRootFields
    {
        $operation = null;
        $fragments = [];

        foreach (Parser::parse($source)->definitions as $definition) {
            if ($definition instanceof OperationDefinitionNode) {
                $operation = $definition;
            }

            if ($definition instanceof FragmentDefinitionNode) {
                $fragments[$definition->name->value] = $definition;
            }
        }

        self::assertInstanceOf(OperationDefinitionNode::class, $operation);

        return new ApiRateLimitGraphQlRootFields($operation, $fragments);
    }

    /**
     * @param list<FieldNode> $fields
     *
     * @return list<string>
     */
    private function fieldNames(array $fields): array
    {
        return array_map(
            static fn (FieldNode $field): string => $field->name->value,
            $fields
        );
    }
}
