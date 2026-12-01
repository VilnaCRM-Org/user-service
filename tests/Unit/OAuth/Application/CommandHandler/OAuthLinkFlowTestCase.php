<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use DateTimeImmutable;

abstract class OAuthLinkFlowTestCase extends UnitTestCase
{
    protected function createLiveSessions(string $userId): AuthSessionRepositoryInterface
    {
        $sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $sessions->method('findById')->willReturn($this->createSession($userId));

        return $sessions;
    }

    protected function createSession(string $ownerId): AuthSession
    {
        return new AuthSession(
            'session-id',
            $ownerId,
            '127.0.0.1',
            'agent',
            new DateTimeImmutable(),
            new DateTimeImmutable('+1 day'),
            false,
        );
    }
}
