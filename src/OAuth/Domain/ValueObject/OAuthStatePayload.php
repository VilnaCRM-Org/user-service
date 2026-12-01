<?php

declare(strict_types=1);

namespace App\OAuth\Domain\ValueObject;

use DateTimeImmutable;

final readonly class OAuthStatePayload
{
    public function __construct(
        public string $provider,
        public string $codeVerifier,
        public string $flowBindingHash,
        public string $redirectUri,
        public DateTimeImmutable $createdAt,
        public ?string $linkUserId = null,
        public ?string $linkSessionId = null,
    ) {
    }

    public function equals(self $other): bool
    {
        return $this->provider === $other->provider
            && $this->codeVerifier === $other->codeVerifier
            && $this->flowBindingHash === $other->flowBindingHash
            && $this->redirectUri === $other->redirectUri
            && $this->createdAt->format('U.u') === $other->createdAt->format('U.u')
            && $this->linkUserId === $other->linkUserId
            && $this->linkSessionId === $other->linkSessionId;
    }
}
