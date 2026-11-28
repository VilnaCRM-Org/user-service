<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Service;

use App\OAuth\Application\Service\SocialIdentityUnlinker;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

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
        );
        $this->userId = $this->faker->uuid();
    }

    public function testUnlinkDeletesTheIdentityAndRemembersTheProviderAccount(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')
            ->willReturn([$identity, $this->createIdentity('google', 'g-1')]);

        $this->identities->expects($this->once())->method('delete')->with($identity);
        $this->unlinked->expects($this->once())
            ->method('save')
            ->with($this->callback($this->isTombstoneOf('gh-42')));

        $this->assertSame('github', $this->unlinker->unlink($this->userId, 'github', false));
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

        $this->identities->expects($this->once())->method('delete');

        $this->unlinker->unlink($this->userId, 'github', true);
    }

    public function testUnlinkOfTheLastWayToSignInIsRefused(): void
    {
        $identity = $this->createIdentity('github', 'gh-42');
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);
        $this->identities->expects($this->never())->method('delete');
        $this->unlinked->expects($this->never())->method('save');

        $this->expectException(LastSignInMethodException::class);

        $this->unlinker->unlink($this->userId, 'github', false);
    }

    public function testUnlinkOfAProviderThatIsNotLinkedIsRefused(): void
    {
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->identities->expects($this->never())->method('delete');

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
