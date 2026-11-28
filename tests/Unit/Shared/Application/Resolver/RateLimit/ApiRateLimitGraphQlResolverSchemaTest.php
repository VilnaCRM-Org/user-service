<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlResolver;
use App\Tests\Unit\UnitTestCase;

final class ApiRateLimitGraphQlResolverSchemaTest extends UnitTestCase
{
    private const SCHEMA_PATH = __DIR__ . '/../../../../../../.github/graphql-spec/spec';

    public function testEveryThrottledMutationExistsInGraphQlSchema(): void
    {
        $schemaMutations = $this->extractSchemaMutations();

        foreach (ApiRateLimitGraphQlResolver::THROTTLED_MUTATIONS as $mutation) {
            self::assertContains(
                $mutation,
                $schemaMutations,
                sprintf('Rate-limited mutation "%s" is missing from the GraphQL schema.', $mutation)
            );
        }
    }

    public function testThrottledMutationsListHasNoDuplicates(): void
    {
        $mutations = ApiRateLimitGraphQlResolver::THROTTLED_MUTATIONS;

        self::assertCount(6, $mutations);
        self::assertSame($mutations, array_values(array_unique($mutations)));
    }

    /**
     * @return list<string>
     */
    private function extractSchemaMutations(): array
    {
        $schema = file_get_contents(self::SCHEMA_PATH);
        self::assertIsString($schema);

        preg_match('/^type Mutation \{(.*?)^\}/ms', $schema, $block);
        self::assertArrayHasKey(1, $block, 'Mutation type not found in GraphQL schema.');

        preg_match_all('/^\s{2}([A-Za-z_][A-Za-z0-9_]*)\(/m', $block[1], $matches);

        return $matches[1];
    }
}
