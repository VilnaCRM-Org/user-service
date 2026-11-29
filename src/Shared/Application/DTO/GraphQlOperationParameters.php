<?php

declare(strict_types=1);

namespace App\Shared\Application\DTO;

/**
 * The query, variables and operation name API Platform executes for one request.
 */
final readonly class GraphQlOperationParameters
{
    /**
     * @param array<array-key, array|bool|float|int|string|null> $variables
     */
    public function __construct(
        public ?string $query,
        public array $variables,
        public ?string $operationName,
    ) {
    }
}
