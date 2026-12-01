<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Service;

use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LinkSessionEndedException;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityUnlinkedException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class SocialIdentityLinkerTest extends UnitTestCase
{
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private UnlinkedSocialIdentityRepositoryInterface&MockObject $unlinked;
    private UserRepositoryInterface&MockObject $users;
    private SocialIdentityLinker $linker;
    private OAuthProvider $provider;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->unlinked = $this->createMock(
            UnlinkedSocialIdentityRepositoryInterface::class
        );
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $idFactory->method('create')->willReturn('new-identity-id');
        $this->linker = new SocialIdentityLinker(
            $this->identities,
            $idFactory,
            $this->unlinked,
            $this->users,
        );
        $this->provider = new OAuthProvider('github');
        $this->userId = $this->faker->uuid();
    }

    public function testTouchUpdatesLastUsedAndSaves(): void
    {
        $identity = $this->createIdentity($this->userId, 'gh-42');
        $before = $identity->getLastUsedAt();

        $this->identities->expects($this->once())->method('save')->with($identity);

        $this->linker->touch($identity);

        $this->assertGreaterThan($before, $identity->getLastUsedAt());
    }

    public function testLinkSavesANewIdentity(): void
    {
        $this->unlinked->method('findByUserAndProviderAccount')->willReturn(null);
        $this->identities->expects($this->once())
            ->method('save')
            ->with($this->callback(
                fn (SocialIdentity $identity): bool => $identity->getId() === 'new-identity-id'
                    && $identity->getUserId() === $this->userId
                    && $identity->getProviderId() === 'gh-42'
                    && $identity->getProvider()->equals($this->provider)
            ));

        $this->linker->link($this->provider, 'gh-42', $this->userId);
    }

    public function testLinkRefusesAProviderAccountTheUserUnlinked(): void
    {
        $this->unlinked->expects($this->once())
            ->method('findByUserAndProviderAccount')
            ->with($this->userId, $this->provider, 'gh-42')
            ->willReturn($this->createTombstone());
        $this->identities->expects($this->never())->method('save');

        $this->expectException(SocialIdentityUnlinkedException::class);

        $this->linker->link($this->provider, 'gh-42', $this->userId);
    }

    public function testLinkToUserSavesBeforeForgettingTheTombstone(): void
    {
        $tombstone = $this->createTombstone();
        $calls = [];
        $this->users->method('findById')->willReturn($this->createUser());
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->unlinked->expects($this->once())
            ->method('findByUserAndProviderAccount')
            ->willReturn($tombstone);
        $this->identities->expects($this->once())->method('save')
            ->willReturnCallback(static function () use (&$calls): void {
                $calls[] = 'save';
            });
        $this->unlinked->expects($this->once())->method('delete')->with($tombstone)
            ->willReturnCallback(static function () use (&$calls): void {
                $calls[] = 'delete';
            });

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');

        $this->assertSame(['save', 'delete'], $calls);
    }

    public function testLinkToUserKeepsTheTombstoneWhenTheSaveFails(): void
    {
        $this->users->method('findById')->willReturn($this->createUser());
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->unlinked->method('findByUserAndProviderAccount')
            ->willReturn($this->createTombstone());
        $this->identities->method('save')
            ->willThrowException(new ProviderAlreadyLinkedException());
        $this->unlinked->expects($this->never())->method('delete');

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');
    }

    public function testLinkToUserWithoutTombstoneDeletesNothing(): void
    {
        $this->users->method('findById')->willReturn($this->createUser());
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->unlinked->method('findByUserAndProviderAccount')->willReturn(null);
        $this->unlinked->expects($this->never())->method('delete');
        $this->identities->expects($this->once())->method('save');

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');
    }

    public function testLinkToUserRefusesAProviderAccountOfAnotherUser(): void
    {
        $this->users->method('findById')->willReturn($this->createUser());
        $this->identities->method('findByProviderAndProviderId')
            ->willReturn($this->createIdentity($this->faker->uuid(), 'gh-42'));
        $this->identities->expects($this->never())->method('save');

        $this->expectException(ProviderAccountAlreadyLinkedException::class);

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');
    }

    public function testLinkToUserRefusesAProviderAccountAlreadyLinkedToTheSameUser(): void
    {
        $this->users->method('findById')->willReturn($this->createUser());
        $this->identities->method('findByProviderAndProviderId')
            ->willReturn($this->createIdentity($this->userId, 'gh-42'));
        $this->identities->expects($this->never())->method('save');

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');
    }

    public function testLinkToUserRefusesASecondAccountOfTheSameProvider(): void
    {
        $this->users->method('findById')->willReturn($this->createUser());
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')
            ->with($this->userId, $this->provider)
            ->willReturn($this->createIdentity($this->userId, 'gh-other'));
        $this->identities->expects($this->never())->method('save');

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');
    }

    public function testLinkToUserFailsWhenTheUserNoLongerExists(): void
    {
        $this->users->method('findById')->willReturn(null);
        $this->identities->expects($this->never())->method('save');

        $this->expectException(LinkSessionEndedException::class);

        $this->linker->linkToUser($this->userId, $this->provider, 'gh-42');
    }

    private function createIdentity(string $ownerId, string $providerId): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            $this->provider,
            $providerId,
            $ownerId,
            new DateTimeImmutable('-1 hour'),
        );
    }

    private function createTombstone(): UnlinkedSocialIdentity
    {
        return new UnlinkedSocialIdentity(
            $this->faker->uuid(),
            $this->provider,
            'gh-42',
            $this->userId,
            new DateTimeImmutable(),
        );
    }

    private function createUser(): User
    {
        return new User(
            $this->faker->safeEmail(),
            $this->faker->lexify('??'),
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->userId),
        );
    }
}
