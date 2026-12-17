<?php

declare(strict_types=1);

namespace App\OAuth\Application\Factory;

use App\OAuth\Domain\ValueObject\OAuthProvider;

final readonly class OAuthProviderFactory
{
    /**
     * Builds the provider from a name typed by a client: trimmed, lowercased.
     *
     * @throws \InvalidArgumentException when the name is blank
     */
    public function create(string $name): OAuthProvider
    {
        return new OAuthProvider(strtolower(trim($name)));
    }
}
