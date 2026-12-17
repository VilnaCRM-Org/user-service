<?php

declare(strict_types=1);

namespace App\Shared\Application\DTO;

/**
 * The root mutation invocations extracted from one GraphQL request, kept on the
 * request so every rate-limit phase reuses them without parsing the body again.
 */
final readonly class GraphQlMutationInvocations
{
    /**
     * @param list<GraphQlMutationInvocation> $invocations
     */
    public function __construct(
        public array $invocations,
    ) {
    }
}
