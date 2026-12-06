<?php

declare(strict_types=1);

namespace App\OAuth\Application\DTO;

use InvalidArgumentException;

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
        if ($linkResult !== null && $this->carriesASession()) {
            throw new InvalidArgumentException(
                'A link flow response carries no session, tokens or 2FA.'
            );
        }
    }

    private function carriesASession(): bool
    {
        return $this->twoFactorEnabled
            || $this->accessToken !== null
            || $this->refreshToken !== null
            || $this->pendingSessionId !== null;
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
