<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure\Repository;

use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Domain\Entity\AuthRefreshToken;
use App\User\Domain\Repository\AuthRefreshTokenRepositoryInterface;
use DateTimeImmutable;
use Doctrine\ODM\MongoDB\DocumentManager;

final class MongoDBAuthRefreshTokenSupersedeIntegrationTest extends UserIntegrationTestCase
{
    private AuthRefreshTokenRepositoryInterface $repository;
    private DocumentManager $documentManager;

    /** @var list<string> */
    private array $sessionIds = [];

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = $this->container->get(AuthRefreshTokenRepositoryInterface::class);
        $this->documentManager = $this->container->get(DocumentManager::class);
    }

    #[\Override]
    protected function tearDown(): void
    {
        foreach ($this->sessionIds as $sessionId) {
            foreach ($this->repository->findBySessionId($sessionId) as $token) {
                $this->repository->delete($token);
            }
        }

        parent::tearDown();
    }

    public function testSupersedeOnlyChangesActiveTokensOfTheSession(): void
    {
        $sessionId = $this->newSessionId();
        $otherSessionId = $this->newSessionId();
        $active = $this->persistToken($sessionId);
        $alreadyRotated = $this->persistToken($sessionId);
        $revoked = $this->persistToken($sessionId);
        $otherSessionActive = $this->persistToken($otherSessionId);
        $excepted = $this->persistToken($sessionId);
        $rotatedAt = new DateTimeImmutable('-30 seconds');
        $this->assertTrue(
            $this->repository->markAsRotatedIfActive($alreadyRotated->getTokenHash(), $rotatedAt)
        );
        $revoked->revoke();
        $this->repository->save($revoked);
        $this->documentManager->clear();

        $supersededAt = new DateTimeImmutable();
        $this->repository->supersedeActiveBySessionId(
            $sessionId,
            $excepted->getId(),
            $supersededAt
        );

        $superseded = $this->reload($active);
        $this->assertSame(
            $supersededAt->getTimestamp(),
            $superseded->getRotatedAt()?->getTimestamp()
        );
        $this->assertTrue($superseded->isGraceUsed());

        $stillActive = $this->reload($excepted);
        $this->assertNull($stillActive->getRotatedAt());
        $this->assertFalse($stillActive->isGraceUsed());

        $untouchedRotated = $this->reload($alreadyRotated);
        $this->assertSame(
            $rotatedAt->getTimestamp(),
            $untouchedRotated->getRotatedAt()?->getTimestamp()
        );
        $this->assertFalse($untouchedRotated->isGraceUsed());

        $untouchedRevoked = $this->reload($revoked);
        $this->assertFalse($untouchedRevoked->isRotated());
        $this->assertFalse($untouchedRevoked->isGraceUsed());

        $otherSession = $this->reload($otherSessionActive);
        $this->assertFalse($otherSession->isRotated());
        $this->assertFalse($otherSession->isGraceUsed());
    }

    public function testSupersedeIsNoOpWhenSessionHasNoActiveToken(): void
    {
        $sessionId = $this->newSessionId();
        $token = $this->persistToken($sessionId);
        $exceptTokenId = $this->faker->uuid();
        $rotatedAt = new DateTimeImmutable('-10 seconds');
        $this->repository->markAsRotatedIfActive($token->getTokenHash(), $rotatedAt);
        $this->documentManager->clear();

        $this->repository->supersedeActiveBySessionId(
            $sessionId,
            $exceptTokenId,
            new DateTimeImmutable()
        );

        $reloaded = $this->reload($token);
        $this->assertSame($rotatedAt->getTimestamp(), $reloaded->getRotatedAt()?->getTimestamp());
        $this->assertFalse($reloaded->isGraceUsed());
    }

    private function newSessionId(): string
    {
        $sessionId = $this->faker->uuid();
        $this->sessionIds[] = $sessionId;

        return $sessionId;
    }

    private function persistToken(string $sessionId): AuthRefreshToken
    {
        $token = new AuthRefreshToken(
            $this->faker->uuid(),
            $sessionId,
            $this->faker->sha256(),
            new DateTimeImmutable('+1 month')
        );
        $this->repository->save($token);

        return $token;
    }

    private function reload(AuthRefreshToken $token): AuthRefreshToken
    {
        $this->documentManager->clear();
        $reloaded = $this->repository->findByTokenHash($token->getTokenHash());
        $this->assertInstanceOf(AuthRefreshToken::class, $reloaded);

        return $reloaded;
    }
}
