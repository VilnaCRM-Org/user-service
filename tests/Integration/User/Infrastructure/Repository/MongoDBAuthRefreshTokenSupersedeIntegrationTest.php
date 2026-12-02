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
        $rotatedAt = new DateTimeImmutable('-30 seconds');
        $tokens = $this->arrangeSessionTokens($sessionId, $rotatedAt);
        $supersededAt = new DateTimeImmutable();

        $this->repository->supersedeActiveBySessionId(
            $sessionId,
            $tokens['excepted']->getId(),
            $supersededAt
        );

        $this->assertRotatedAt($tokens['active'], $supersededAt, true);
        $this->assertNeverRotated($tokens['excepted']);
        $this->assertRotatedAt($tokens['alreadyRotated'], $rotatedAt, false);
        $this->assertNeverRotated($tokens['revoked']);
        $this->assertNeverRotated($tokens['otherSession']);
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

    /**
     * @return array<string, AuthRefreshToken>
     */
    private function arrangeSessionTokens(
        string $sessionId,
        DateTimeImmutable $rotatedAt
    ): array {
        $tokens = [
            'active' => $this->persistToken($sessionId),
            'alreadyRotated' => $this->persistToken($sessionId),
            'revoked' => $this->persistToken($sessionId),
            'otherSession' => $this->persistToken($this->newSessionId()),
            'excepted' => $this->persistToken($sessionId),
        ];
        $this->assertTrue($this->repository->markAsRotatedIfActive(
            $tokens['alreadyRotated']->getTokenHash(),
            $rotatedAt
        ));
        $tokens['revoked']->revoke();
        $this->repository->save($tokens['revoked']);
        $this->documentManager->clear();

        return $tokens;
    }

    private function assertRotatedAt(
        AuthRefreshToken $token,
        DateTimeImmutable $expectedRotatedAt,
        bool $expectedGraceUsed
    ): void {
        $reloaded = $this->reload($token);
        $this->assertSame(
            $expectedRotatedAt->getTimestamp(),
            $reloaded->getRotatedAt()?->getTimestamp()
        );
        $this->assertSame($expectedGraceUsed, $reloaded->isGraceUsed());
    }

    private function assertNeverRotated(AuthRefreshToken $token): void
    {
        $reloaded = $this->reload($token);
        $this->assertNull($reloaded->getRotatedAt());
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
