<?php

declare(strict_types=1);

namespace App\User\Application\DTO;

final readonly class PasskeyPublicKeyOptions
{
    /**
     * @param array<string, scalar|array|null> $payload
     */
    public function __construct(
        private string $json,
        private array $payload
    ) {
    }

    public function getJson(): string
    {
        return $this->json;
    }

    /**
     * @return array<string, scalar|array|null>
     */
    public function getPayload(): array
    {
        return $this->payload;
    }
}
