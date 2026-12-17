<?php

declare(strict_types=1);

namespace App\Shared\Application\DTO;

/**
 * One occurrence of a root mutation field together with its resolved `input`.
 */
final readonly class GraphQlMutationInvocation
{
    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     */
    public function __construct(
        public string $field,
        public array $input,
    ) {
    }
}
