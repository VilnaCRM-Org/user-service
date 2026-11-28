<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Service;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Domain\Collection\AuthSessionCollection;
use App\User\Domain\Entity\AuthRefreshToken;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Factory\Event\SessionRevocationEventFactoryInterface;
use App\User\Domain\Repository\AuthRefreshTokenRepositoryInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class OtherSessionsRevokerTest extends UnitTestCase
{
    private AuthSessionRepositoryInterface&MockObject $sessions;
    private AuthRefreshTokenRepositoryInterface&MockObject $refreshTokens;
    private SessionRevocationEventFactoryInterface&MockObject $eventFactory;
    private OtherSessionsRevoker $revoker;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $this->refreshTokens = $this->createMock(AuthRefreshTokenRepositoryInterface::class);
        $this->eventFactory = $this->createMock(SessionRevocationEventFactoryInterface::class);
        $this->revoker = new OtherSessionsRevoker($this->sessions, $this->refreshTokens, $this->eventFactory);
    }

    public function testRevokesOnlyOtherActiveSessionsAndTheirActiveRefreshTokens(): void
    {
        $current = $this->session('current');
        $alreadyRevoked = $this->session('revoked');
        $alreadyRevoked->revoke();
        $other = $this->session('other');
        $active = $this->refreshToken('other');
        $revokedToken = $this->refreshToken('other');
        $revokedToken->revoke();
        $this->sessions->method('findByUserId')
            ->with('uid')
            ->willReturn(new AuthSessionCollection($current, $alreadyRevoked, $other));
        $this->sessions->expects($this->once())
            ->method('save')
            ->with($this->callback(
                static fn (AuthSession $s): bool => $s->getId() === 'other' && $s->isRevoked()
            ));
        $this->refreshTokens->expects($this->once())
            ->method('findBySessionId')
            ->with('other')
            ->willReturn([$revokedToken, $active]);
        $this->refreshTokens->expects($this->once())
            ->method('save')
            ->with($this->callback(
                static fn (AuthRefreshToken $t): bool => $t->getId() === $active->getId() && $t->isRevoked()
            ));
        $event = new AllSessionsRevokedEvent('uid', 'password_change', 1, 'eid');
        $this->eventFactory->expects($this->once())
            ->method('createAllSessionsRevoked')
            ->with('uid', 'password_change', 1, 'eid')
            ->willReturn($event);

        $this->assertSame($event, $this->revoker->revoke('uid', 'current', 'password_change', 'eid'));
        $this->assertFalse($current->isRevoked());
    }

    public function testReportsZeroWhenThereIsNothingToRevoke(): void
    {
        $this->sessions->method('findByUserId')->willReturn(new AuthSessionCollection($this->session('current')));
        $this->sessions->expects($this->never())->method('save');
        $this->eventFactory->expects($this->once())
            ->method('createAllSessionsRevoked')
            ->with('uid', 'password_change', 0, 'eid')
            ->willReturn(new AllSessionsRevokedEvent('uid', 'password_change', 0, 'eid'));

        $this->revoker->revoke('uid', 'current', 'password_change', 'eid');
    }

    private function session(string $id): AuthSession
    {
        $createdAt = new DateTimeImmutable('-5 minutes');

        return new AuthSession($id, 'uid', '127.0.0.1', 'UA', $createdAt, $createdAt->modify('+15 minutes'), false);
    }

    private function refreshToken(string $sessionId): AuthRefreshToken
    {
        return new AuthRefreshToken(
            $this->faker->uuid(),
            $sessionId,
            $this->faker->sha256(),
            new DateTimeImmutable('+1 month')
        );
    }
}
