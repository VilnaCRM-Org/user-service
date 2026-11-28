<?php

declare(strict_types=1);

namespace App\OAuth\Application\DTO;

/**
 * @psalm-api
 */
final readonly class HandleOAuthCallbackResponse
{
    /**
     * `$linkResult` is the outcome of a link flow: "linked" or the stable error
     * code of the refusal. A link flow never carries a session, so it has
     * neither tokens nor 2FA.
     */
    public function __construct(
        private bool $twoFactorEnabled,
        private ?string $accessToken = null,
        private ?string $refreshToken = null,
        private ?string $pendingSessionId = null,
        private ?string $linkResult = null,
    ) {
    }

    public function isTwoFactorEnabled(): bool
    {
        return $this->twoFactorEnabled;
    }

    public function getAccessToken(): ?string
    {
        return $this->accessToken;
    }

    public function getRefreshToken(): ?string
    {
        return $this->refreshToken;
    }

    public function getPendingSessionId(): ?string
    {
        return $this->pendingSessionId;
    }

    public function isLinkFlow(): bool
    {
        return $this->linkResult !== null;
    }

    public function getLinkResult(): ?string
    {
        return $this->linkResult;
    }
}
