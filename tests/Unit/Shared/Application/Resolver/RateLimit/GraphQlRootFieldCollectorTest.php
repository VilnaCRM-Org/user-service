<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\GraphQlRootFieldCollector;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Language\AST\FieldNode;
use GraphQL\Language\AST\OperationDefinitionNode;
use GraphQL\Language\Parser;

final class GraphQlRootFieldCollectorTest extends UnitTestCase
{
    public function testFieldsAreReturnedAsAListInDocumentOrder(): void
    {
        $document = Parser::parse(
            'mutation { a: signOutUser(input: {}) { id } b: refreshTokenUser(input: {}) { id } }'
        );
        $operation = $document->definitions[0];
        self::assertInstanceOf(OperationDefinitionNode::class, $operation);

        $fields = (new GraphQlRootFieldCollector())->collect($document, $operation);

        self::assertSame([0, 1], array_keys($fields));
        self::assertSame(
            ['signOutUser', 'refreshTokenUser'],
            array_map(static fn (FieldNode $field): string => $field->name->value, $fields)
        );
    }
}
