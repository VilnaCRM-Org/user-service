<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

abstract class DomainException extends \RuntimeException
{
    /**
     * Stable, machine-readable code. Once released it never changes;
     * see docs/graphql-error-codes.md.
     */
    abstract public function getErrorCode(): string;

    abstract public function getTranslationTemplate(): string;

    /**
     * Extra machine-readable data exposed to GraphQL clients.
     *
     * @return array<string, string>
     *
     * @psalm-return array<never, never>
     */
    public function getErrorExtensions(): array
    {
        return [];
    }

    /**
     * @psalm-return array<never, never>
     */
    public function getTranslationArgs(): array
    {
        return [];
    }
}
