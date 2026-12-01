<?php

declare(strict_types=1);

namespace App\OAuth\Application\DTO;

/**
 * Read model of a linked social provider, as shown to its owner.
 *
 * It deliberately carries neither the provider account id nor any token.
 *
 * @psalm-api
 */
final readonly class SocialIdentityPayload
{
    public function __construct(
        private string $provider,
        private string $createdAt,
        private string $lastUsedAt,
    ) {
    }

    public function getId(): string
    {
        return $this->provider;
    }

    public function getProvider(): string
    {
        return $this->provider;
    }

    public function getCreatedAt(): string
    {
        return $this->createdAt;
    }

    public function getLastUsedAt(): string
    {
        return $this->lastUsedAt;
    }
}
