<?php

declare(strict_types=1);

namespace App\Shared\Domain\ValueObject;

/**
 * The outcome of an attempt to claim a message, with the token that fences the claim.
 *
 * Only a claimed message carries a token. The token proves ownership, so a worker whose
 * lease was taken over cannot settle the claim of the worker that took it over.
 */
final readonly class Claim
{
    public function __construct(
        public ClaimResult $result,
        public string $token = ''
    ) {
    }
}
