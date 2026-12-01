<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Service;

use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\OAuth\Application\Service\SocialIdentityUnlinker;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;

final class SocialIdentityUnlinkerTest extends UnitTestCase
{
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private UnlinkedSocialIdentityRepositoryInterface&MockObject $unlinked;
    private SocialIdentityUnlinker $unlinker;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->unlinked = $this->createMock(
            UnlinkedSocialIdentityRepositoryInterface::class
        );
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $idFactory->method('create')->willReturn('tombstone-id');
        $this->unlinker = new SocialIdentityUnlinker(
            $this->identities,
            $this->unlinked,
            $idFactory,
            new OAuthProviderFactory(),
        );
        $this->userId = $this->faker->uuid();
    }

    public function testUnlinkDeletesTheIdentityAndRemembersTheProviderAccount(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')
            ->willReturn([$identity, $this->createIdentity('google', 'g-1')]);

        $this->unlinked->expects($this->once())
            ->method('findByUserAndProviderAccount')
            ->with($this->userId, new OAuthProvider('github'), 'gh-42')
            ->willReturn(null);
        $this->identities->expects($this->once())
            ->method('removeAndRecordUnlink')
            ->with($identity, $this->callback($this->isTombstoneOf('gh-42')));
        $this->identities->expects($this->never())->method('delete');

        $this->assertSame('github', $this->unlinker->unlink($this->userId, 'github', false));
    }

    public function testUnlinkReusesTheRecordOfAnEarlierUnlink(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $earlier = new UnlinkedSocialIdentity(
            'earlier-id',
            new OAuthProvider('github'),
            'gh-42',
            $this->userId,
            new DateTimeImmutable('-1 day'),
        );
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->unlinked->method('findByUserAndProviderAccount')->willReturn($earlier);

        $this->identities->expects($this->once())
            ->method('removeAndRecordUnlink')
            ->with($identity, $this->identicalTo($earlier));

        $this->unlinker->unlink($this->userId, 'github', true);
    }

    public function testAssertUnlinkableReturnsTheIdentityWithoutChangingAnything(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')
            ->willReturn([$identity, $this->createIdentity('google', 'g-1')]);
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');

        $this->assertSame(
            $identity,
            $this->unlinker->assertUnlinkable($this->userId, 'github', false)
        );
    }

    public function testAssertUnlinkableRefusesTheLastWayToSignIn(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);

        $this->expectException(LastSignInMethodException::class);

        $this->unlinker->assertUnlinkable($this->userId, 'github', false);
    }

    public function testAssertUnlinkableAllowsTheOnlyIdentityWithAKnownPassword(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->expects($this->never())->method('findByUserId');

        $this->assertSame(
            $identity,
            $this->unlinker->assertUnlinkable($this->userId, 'github', true)
        );
    }

    public function testUnlinkNormalizesTheProviderName(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->expects($this->once())
            ->method('findByUserIdAndProvider')
            ->with($this->userId, new OAuthProvider('github'))
            ->willReturn($identity);

        $this->assertSame('github', $this->unlinker->unlink($this->userId, "  GitHub\t", true));
    }

    public function testUnlinkOfTheOnlyIdentitySucceedsWithAKnownPassword(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);

        $this->identities->expects($this->once())->method('removeAndRecordUnlink');

        $this->unlinker->unlink($this->userId, 'github', true);
    }

    public function testUnlinkOfTheLastWayToSignInIsRefused(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');

        $this->expectException(LastSignInMethodException::class);

        $this->unlinker->unlink($this->userId, 'github', false);
    }

    public function testConcurrentUnlinksCannotRemoveTheLastWayToSignIn(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        // Both unlinks counted two identities before deleting; the other one is gone now.
        $this->identities->expects($this->exactly(2))
            ->method('findByUserId')
            ->willReturnOnConsecutiveCalls(
                [$identity, $this->createIdentity('google', 'g-1')],
                [],
            );
        $this->identities->expects($this->once())
            ->method('removeAndRecordUnlink')
            ->with($identity, $this->isInstanceOf(UnlinkedSocialIdentity::class));
        $this->identities->expects($this->once())
            ->method('restoreAndForgetUnlink')
            ->with(
                $this->callback(
                    fn (SocialIdentity $restored): bool => $this->snapshot($restored)
                        === $this->snapshot($identity)
                ),
                $this->isInstanceOf(UnlinkedSocialIdentity::class),
            );

        $this->expectException(LastSignInMethodException::class);

        $this->unlinker->unlink($this->userId, 'github', false);
    }

    public function testAFailedRecountPutsTheIdentityBackAndRethrows(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->expects($this->exactly(2))
            ->method('findByUserId')
            ->willReturnCallback(function () use ($identity): array {
                static $calls = 0;
                if (++$calls === 2) {
                    throw new RuntimeException('connection lost');
                }

                return [$identity, $this->createIdentity('google', 'g-1')];
            });
        $this->identities->expects($this->once())->method('restoreAndForgetUnlink');

        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage('connection lost');

        $this->unlinker->unlink($this->userId, 'github', false);
    }

    public function testTheRestoredIdentityKeepsItsLastUsedTime(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $lastUsed = new DateTimeImmutable('-3 days');
        $identity->touchLastUsed($lastUsed);
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturnOnConsecutiveCalls(
            [$identity, $this->createIdentity('google', 'g-1')],
            [],
        );
        $this->identities->expects($this->once())
            ->method('restoreAndForgetUnlink')
            ->with($this->callback(
                static fn (SocialIdentity $r): bool => $r->getLastUsedAt() == $lastUsed
                    && $r->getLastUsedAt() != $r->getCreatedAt()
            ));

        $this->expectException(LastSignInMethodException::class);

        $this->unlinker->unlink($this->userId, 'github', false);
    }

    public function testAProviderAccountTakenMeanwhileSurfacesInsteadOfBeingSwallowed(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturnOnConsecutiveCalls(
            [$identity, $this->createIdentity('google', 'g-1')],
            [],
        );
        $this->identities->method('restoreAndForgetUnlink')
            ->willThrowException(new ProviderAccountAlreadyLinkedException());

        $this->expectException(ProviderAccountAlreadyLinkedException::class);

        $this->unlinker->unlink($this->userId, 'github', false);
    }

    public function testUnlinkWithAKnownPasswordNeverRecounts(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->expects($this->never())->method('findByUserId');
        $this->identities->expects($this->never())->method('restoreAndForgetUnlink');

        $this->unlinker->unlink($this->userId, 'github', true);
    }

    public function testUnlinkOfAProviderThatIsNotLinkedIsRefused(): void
    {
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');

        $this->expectException(SocialIdentityNotFoundException::class);

        $this->unlinker->unlink($this->userId, 'github', true);
    }

    public function testUnlinkOfABlankProviderIsRefusedWithoutQuery(): void
    {
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');

        $this->expectException(SocialIdentityNotFoundException::class);

        $this->unlinker->unlink($this->userId, '   ', true);
    }

    private function isTombstoneOf(string $providerId): \Closure
    {
        return fn (UnlinkedSocialIdentity $item): bool => $item->getId() === 'tombstone-id'
            && (string) $item->getProvider() === 'github'
            && $item->getProviderId() === $providerId
            && $item->getUserId() === $this->userId;
    }

    /**
     * @return array<string, object|string>
     */
    private function snapshot(SocialIdentity $identity): array
    {
        return [
            'id' => $identity->getId(),
            'providerId' => $identity->getProviderId(),
            'provider' => (string) $identity->getProvider(),
            'userId' => $identity->getUserId(),
            'createdAt' => $identity->getCreatedAt(),
            'lastUsedAt' => $identity->getLastUsedAt(),
        ];
    }

    private function createIdentity(string $provider, string $providerId): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            new OAuthProvider($provider),
            $providerId,
            $this->userId,
            new DateTimeImmutable(),
        );
    }
}
