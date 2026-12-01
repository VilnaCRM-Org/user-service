<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext\Input;

/**
 * Mutation input made of the given fields; null fields are left out.
 */
final readonly class GenericUserGraphQLMutationInput extends GraphQLMutationInput
{
    /**
     * @param array<string, string|null> $fields
     */
    public function __construct(private array $fields)
    {
    }

    /**
     * @return array<string, string>
     */
    #[\Override]
    public function toArray(): array
    {
        return array_filter(
            $this->fields,
            static fn (?string $value): bool => $value !== null
        );
    }
}
