<?php

declare(strict_types=1);

namespace App\User\Domain\Factory;

use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Entity\ConfirmationTokenInterface;

final readonly class ConfirmationTokenFactory implements
    ConfirmationTokenFactoryInterface
{
    public function __construct(private int $tokenLength)
    {
    }

    #[\Override]
    public function create(string $userID): ConfirmationTokenInterface
    {
        return $this->createFromPlainToken($this->generatePlainToken(), $userID);
    }

    /**
     * Wraps a known plaintext token. Not part of the factory interface: only
     * fixtures and tests that must know the plaintext depend on it.
     */
    public function createFromPlainToken(
        string $plainToken,
        string $userID
    ): ConfirmationToken {
        // Hash mirrors RedisTokenRepository::find(); kept inline because the
        // project's PHPMD cleancode ruleset forbids static access here. The
        // repository tests pin both sides to the same algorithm.
        return new ConfirmationToken(
            hash('sha256', $plainToken),
            $userID,
            $plainToken
        );
    }

    #[\Override]
    public function rotate(
        ConfirmationTokenInterface $previous
    ): ConfirmationTokenInterface {
        $token = $this->createFromPlainToken(
            $this->generatePlainToken(),
            $previous->getUserID()
        );
        $token->setTimesSent($previous->getTimesSent());
        $token->setAllowedToSendAfter($previous->getAllowedToSendAfter());

        return $token;
    }

    private function generatePlainToken(): string
    {
        return bin2hex(random_bytes($this->tokenLength));
    }
}
